//! Windows service integration (C4) — compiled only on Windows with
//! `--features winsvc`. The installer registers `ros-server --winsvc-service`
//! … actually no: the SCM launches the same binary with no arguments, and
//! `try_service_dispatch` decides at startup which world we are in:
//!
//! - launched by the service control manager → `service_dispatcher::start`
//!   never returns; the whole server runs under SCM with Stop handled by the
//!   control handler feeding the same shutdown future the console path uses.
//! - launched from a console → the dispatcher fails to connect and the
//!   caller falls through to the interactive startup.

use std::ffi::OsString;
use std::time::Duration;

use tokio::sync::mpsc;
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

pub const SERVICE_NAME: &str = "RestaurantOS";

define_windows_service!(fsm_main, service_main);

/// Called first thing from `main`. Under the SCM this never returns; from a
/// console the dispatcher cannot connect and the caller continues.
pub fn try_service_dispatch() {
    let _ = service_dispatcher::start(SERVICE_NAME, fsm_main);
}

/// Entry point the SCM invokes. Builds a dedicated tokio runtime (a service
/// process has no `#[tokio::main]` to lean on) and runs the server inside
/// the SCM state machine.
fn service_main(_arguments: Vec<OsString>) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime for the Windows service");
    if let Err(error) = runtime.block_on(run_service()) {
        eprintln!("RestaurantOS service failed: {error:?}");
    }
}

// The crate's own Result covers register/status calls; the server future
// returns Box<dyn Error>, so the aggregate uses the boxed error too.
async fn run_service() -> Result<(), Box<dyn std::error::Error>> {
    // The Stop control feeds the same shutdown future `run_server` normally
    // gets from Ctrl-C/SIGTERM, so both worlds drain the identical way.
    let (shutdown_tx, mut shutdown_rx) = mpsc::channel::<()>(1);
    let event_handler = move |control_event| -> ServiceControlHandlerResult {
        match control_event {
            ServiceControl::Stop | ServiceControl::Shutdown | ServiceControl::Preshutdown => {
                let _ = shutdown_tx.try_send(());
                ServiceControlHandlerResult::NoError
            }
            // Every service must accept Interrogate, even as a no-op.
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };
    let status_handle = service_control_handler::register(SERVICE_NAME, event_handler)?;

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::StartPending,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        // Embedded-PG setup (download on first boot) can take minutes.
        wait_hint: Duration::from_secs(120),
        process_id: None,
    })?;

    let server = crate::run_server(async move {
        let _ = shutdown_rx.recv().await;
    });
    let result = server.await;

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::from_secs(5),
        process_id: None,
    })?;

    result
}
