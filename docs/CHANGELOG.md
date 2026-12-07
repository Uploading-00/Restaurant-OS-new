# سجل الإصدارات — Restaurant OS

الصيغة مستوحاة من [Keep a Changelog](https://keepachangelog.com/ar/1.1.0/)،
والترقيم من [Semantic Versioning](https://semver.org/lang/ar/).

## [Unreleased]
### 2026-12-07 — المسار الموازي: ترقيم موحّد — `resolve_page`/`page_offset` بدل 16 سطراً مكرراً في 16 معالجاً

- **`response::resolve_page(page, page_size, default_size, max_size)`**: نقطة بناء واحدة لسياسة
  كل نهاية قائمة — والسقف والافتراضي **وسيطان صريحان عمداً** فتبقى سياسات كل نهاية منشورة كما
  هي (القوائم الواسعة 50→100، الدفاتر والسبول 25→100، الكتالوج 100→200) وتدقيق الdiff يسير.
  تُعيد `(page, page_size)` فتبقى أسماء المتغيرات في كل معالج كما هي — أدنى diff ممكن.
- **`response::page_offset(page, page_size)`** يغني عن حساب `(page-1)*page_size` اليدوي عند كل
  `.bind(...)` (16 موضعاً) — ونقي ومقيّد فلا OFFSET سالب أبداً.
- **16 معالجاً** أُعيدت كتابتها آلياً (سطرا الحلّ + ربط الoffset + توسيع استيراد response):
  audit · users · payments · journal · invoices · inventory items/movements · products ·
  purchasing · printing · customers · employees · financial · orders · backups · shifts.
  `auth/sessions` يثبّت الصفحة 1 بلا query — لم يكن مكرراً فعلياً فبقي كما هو.
- **3 اختبارات وحدة جديدة** (190/190): سياسات النهايات بالضبط، تصنيب المدخلات العدائية كما
  كانت الأسطر اليدوية، ورياضيات الoffset ‏(صفر في الصفحة الأولى، دفاعي غير سالب) — بوابة
  «ثبات الصفحات» التي اشترطتها الخطة.
- البوابات: fmt/clippy ‏نظيف · ‏**190/190 unit** · **جناح التكامل كاملاً 30/30** · embedded-pg ✓.

### 2026-12-07 — المسار الموازي: توحيد بناء `AuditActor` — منشئ واحد بدل ~45 حرفياً مكرراً

- **`AuditActor::for_user(user_id, username)`**: نقطة البناء الوحيدة لشكل (مستخدم، اسم، بلا
  IP) — الحامل لعنوان الشبكة يمدّه بالصيغة الوظيفية بدل إعادة سرد الحقول:
  `AuditActor { ip: Some(..), ..AuditActor::for_user(..) }` (نمط logout).
  **`AuditActor::for_system(username, ip)`** للفاعلين غير-المستخدمين (كود الاسترجاع P7).
- **39 بناءً حرفياً** أُعيدت كتابتها آلياً عبر 20 ملفاً (regex على الشكل المتطابق حرفياً)،
  + 2 يدوياً: `system/recovery` → `for_system`، و`auth/sessions` (logout) → صيغة التمدد.
  الـ6 ‏wrappers المحلية السابقة (`actor`/`audit_actor` في hr/orders/backup/shifts/inventory/
  purchasing) بقيت تفويضات سطر-واحد — حذفها churn ‏بلا فائدة في هذه الشريحة.
- المتبقي حرفياً **مشروع لا مكرر**: `orders/lifecycle` (فاعل من `opened_by` لطلب قديم غير
  مرتبط بجلسة)، `auth/login` (`user_id` شرطي حسب نتيجة التحقق)، وتعريف البنية واختبارها.
- **بوابة الشريحة حرفياً «الاختبارات نفسها تمر»**: ‏187/187 unit (اختبار منشئات جديد) +
  **جناح التكامل كاملاً 30/30** + clippy `-D warnings` + fmt + فحص مسار embedded-pg — كلها
  خضراء قبل وبعد بلا أي تغيير سلوك.

### 2026-12-07 — C2/2: إعلان mDNS ‏`_ros._tcp` — اكتشاف الخادم بلا كتابة IP

- **`system/discovery.rs`** + `mdns-sd 0.22.1` (pure-Rust، بلا runtime ‏async خارجي): عند الإقلاع
  يعلن الخادم خدمة `_ros._tcp.local.` — instance ‏ASCII مشتق من اسم المطعم (تنظيف حلقيق:
  إسقاط غير-ASCII، شرطات بدل المسافات، ≤63 حرفاً، fallback ‏`restaurant-os`)، والاسم الحقيقي
  (UTF-8) ينتقل في سجل TXT مع `version` و`api=/api/v1` و`web=1/0` (حسب `ROS_WEB_DIR`).
  `enable_addr_auto` ينشر عناوين الواجهات الحقيقية؛ الحلقة تُشغَّل بجوار حلقات الخلفية الأخرى
  (`main.rs`) وتحيا حتى خروج العملية، مع نتيجة تسجيل تُسجَّل log ‏بصراحة (فشل mDNS **لا يوقف
  الخادم أبداً** — الاكتشاف يبقى off فقط).
- **`ROS_MDNS_DISABLE=true`** يعطل الإعلان (شبكات تمنع multicast)؛ حقل جديد `mdns_enabled` في
  Config/fixture الاختبارية.
- الاختبارات: 4 وحدة (fallback ‏العربي، تنظيف ASCII، سقف 63 حرفاً، عقد السجل: fullname/port/
  TXT) — **بلا شبكة**؛ CI لا يلمس multicast. الوثائق: OPERATIONS §1 (سطر المنفذ 5353/UDP +
  شرح الاكتشاف).

### 2026-12-07 — C2/P7: استرجاع قفل الأجهزة — كود لمرة واحدة و`POST /setup/recover` مع تدوير الكود

- **التوليد عند الإكمال**: إكمال معالج الإعداد (`POST /setup/initialize`) يولّد كود استرجاع
  مرة-واحدة (16 رمزاً من أبجدية بلا رموز ملتبسة — ‏80 بت عشوائية، يُعرض مجمّعاً `XXXX-XXXX-XXXX-XXXX`)
  في **نفس معاملة** إنشاء المالك، ويُخزَّن **hash ‏SHA-256 فقط** في جدول جديد
  (`setup_recovery_codes` — ترحيل 0020). صفحة الإعداد `/setup` تعرضه الآن صراحةً مع تحذير «يُعرض
  مرة واحدة — احفظه مع سجلات التثبيت»، وتفصيل التدقيق يتضمن `recovery_code_issued`.
- **`POST /setup/recover`** (عام، في موجه rate-limit المستقل): `{recovery_code, device_id}` →
  يفحص الكود (تطبيع يزيل الفواصل والحالة)، **يستهلكه ذرياً**، يفوّض **جهازاً معلّقاً واحداً فقط**
  (بنفس دلالات تفويض المدير — الأجهزة المبطلة يُعاد تسجيلها لا إحياؤها)، ويُصدر **كوداً بديلاً
  جديداً** في الاستجابة نفسها (يُعرض مرة واحدة) — فلا يُحرق الاسترجاع نفسه أبداً. خطأ معرّف الجهاز
  يتراجع عن الاستهلاك (خطأ المعاملة) فلا يُضيع الكود على خطأ مطبعي. يُرفض `409` قبل اكتمال الإعداد.
- **الأمن**: حد خاص `ROS_RECOVERY_RATE_MAX` (افتراضي 5/دقيقة لكل IP — دلو `Recovery` مستقل عن
  المعالج والدخول)، وكل استخدام يُراجَع داخل معاملة الاسترجاع نفسها كـ
  `security.device_recovered` بفاعل `recovery-code` + IP — فشل التدقيق يُسقط التغيير. يُنشر حدث
  `devices.connected` الحي (via: recovery) لأصحاب المصلحة في الواجهات.
- **الواجهة**: نموذج «قُفلت كل الأجهزة؟ استرجاع بكود التثبيت» في صفحة `/setup` نفسها (كود + معرّف
  الجهاز المعلّق) — المخرج متاح بلا أي عميل خاص، ويصلح للمحطات مباشرة.
- **الاختبارات**: 3 اختبارات وحدة (تنسيق الكود/التطبيع/التجميع) + تكامل
  `recovery_code_restores_the_device_gate`: رفض قبل الإعداد → توليد وعرض → قفل فعلي بعد إبطال
  الجهاز الوحيد (403 للجهازين المبطل والمعلّق) → رفض الكود الخطأ (401) → استرجاع ناجح + تدوير →
  دخول ناجح → الكود المستهلك ميت (401) → الكود البديل يعمل. النوع `RecoveryResponse` مولَّد لـ
  `@ros/types` (ts-rs).
- الوثائق: API (جدول المعالج + الدلالات)، OPERATIONS §4.2 (إجراء الاسترجاع للمشغّل).

### 2026-12-07 — الحوكمة: `MASTER-PLAN.md` الخارطة الحية الموحَّدة (إلى v1.7.0) + توحيد ترقيم القرارات D-28…D-32

- **docs/MASTER-PLAN.md** (جديدة): تجميع كل ما اتفق عليه في خارطة حية واحدة — الهدف القابل
  للقياس والمبادئ · سجل القرارات الموقعة كاملاً (P1–P9 + P3–P6 + D-28…D-32) والنطاق المغلق
  نهائياً · المسار الحرج C2→C3→C4→QA §7.8→التوقيع/التحديث→وسم v1.5.0→v1.6.0/v1.7.0 · المسار
  الموازي للديون · تسلسل release.yml النهائي (Authenticode + minisign + SBOM + تحقق على نظيف) ·
  خيارات توقيع Authenticode (قرار شراء للمالك) · جدول المخاطر الموسّع (R3 فقدان مفتاح التوقيع) ·
  KPIs وقواعد الحوكمة. مع صندوق حالة موثّق: الخطوة 0 منجزة مبكراً (أول Setup.exe غير موقّع،
  تشغيل 47838360804) وP7 منجزة على `feat/c2-discovery`.
- **توحيد ترقيم القرارات** في `DECISIONS.md`: سياسات W4 الموقعة تُعرف بترقيم مزدوج
  **D-28…D-32 ≡ P10–P14** (قسم D-series جديد يشير إلى PROPOSALS-W4 وجدولة ما بعد 1.5.0؛
  D-28 يعدّل D-12/D-16 وD-29 يعدّل D-6 وD-30 يكمل قصة D-21) — المرجعية في MASTER-PLAN هي
  D-series. ملاحظة توثيقية: جدول القرارات في مسودة المالك كان يؤرخ الاعتماد 2026-12-08
  وصُحّح إلى تاريخ التوقيع الفعلي **2026-12-07**.
- `IMPROVEMENT-PLAN.md` §8.3 أصبح يشير صراحةً إلى MASTER-PLAN.md كخارطة حية (ويحفظ اللقطة
  الأصلية) · `INDEX.md` محدَّث (سجل القرارات كلها معتمدة الآن — لا معلّق).

### 2026-12-07 — الحوكمة: §8.3 الخطة التنفيذية إلى v1.5.0 + اعتماد Sprint 0 كاملاً (P3–P6، P10–P14)

- **IMPROVEMENT-PLAN.md → v1.3**: إضافة **§8.3 — الخطة التنفيذية الشاملة من الحالة الراهنة إلى
  v1.5.0 «منتج مكتمل»**: Sprint 0 (قرارات المالك) · المسار 1 بترتيب صارم — 1.1 إصلاح بناء الإصدار
  (**منجزة مبكراً**: أول Setup.exe غير موقّع أخضر، تشغيل 47838360804 على `c367148`) → 1.2 C2
  اكتشاف/إقران/استرجاع → 1.3 C3 TLS تلقائي → 1.4 C4 المثبّت → 1.5 QA «الطفل» §7.8 على ويندوز
  نظيف (بوابة M3) · المسار 2: ديون سلوك-محفوظ (طباعة Rust، TanStack Query، AuditActor، الترقيم،
  ts-rs) بـPR منفصلة دائماً · المسار 3: M3 توقيع + updater + وسم v1.5.0 · المسار 4: W4 بعد 1.5.0 ·
  الجدول الزمني (7–8 أسابيع) وتعريف «انتهينا» (KPIs).
- **DECISIONS.md — Sprint 0 اعتمدها المالك في 2026-12-07**: **P3** وندوز أولاً → Linux → macOS ·
  **P4** وكيل طباعة Rust (~300 سطر بعقد ROS-PRINT-001) يُدفن في المثبّت · **P5** سجلات 30 يوماً ·
  نسخة يومية/احتفاظ 14 · USB أسبوعي · RPO مبدئي 24h · **P6** اعتماد D-1…D-19 كما نُفّذت · وجديدة:
  **P10** COGS بالمتوسط المرجّح + قيد آلي (5000/1200) — 1.6.0 · **P11** الضريبة أ+ب — بعد 1.5.0 ·
  **P12** شاشة العميل برمز اقتران 6 أرقام/5 دقائق — بعد أسبوعي تشغيل ميداني · **P13** الولاء مؤجَّل
  (تعارض spec 24؛ أي تفعيل لاحق يتطلب ADR) · **P14** النادل يبقى مؤجَّلاً (داخل POS). بذلك كل
  القرارات المنتجية المانعة لمسار v1.5.0 موقّعة؛ المتبقي تشغيلي فقط (اختيار شهادة التوقيع في M3،
  ونافذة التشغيل الميداني قبل بناء P12).
- افتُتح فرع **`feat/c2-discovery`** في worktree منفصل (شجرة العمل المشتركة تبقى لإعادة التطوير
  البصرية الجارية) — البدء بأجزاء C2 **الخادمية** أولاً: P7 استرجاع قفل الأجهزة
  (`POST /setup/recover`) ثم إعلان `_ros._tcp` عبر mDNS؛ معالج WS في Admin بعد هبوط إعادة التطوير.

### 2026-12-07 — أمن التبعيات: `serde_json` 1.0.157 (RUSTSEC-2026-0649/-0650) + تصنيف `basic-toml`

- ترقية **`serde_json` 1.0.154 → 1.0.157** في أقفال الأربعة (الخادم + أغلفة Tauri
  الثلاثة — النسخ المشحونة في المثبّت لا تبقى على نسخة ثغرة): إغلاق
  **RUSTSEC-2026-0649** (`RawValue` من `Map` يتخطى تحقق JSON) و**RUSTSEC-2026-0650**
  (فيضان المكدس عند تحليل قيم من مدخلات غير موثوقة) — والثانية تهمّنا مباشرة لأننا
  نحلل مدخلات العملاء. كلا التنبيهين جديد فاحمرّ فحوص الأمن وسلسلة التوريد على كل
  التشغيلات الأخيرة دفعة واحدة.
- **تصنيف `RUSTSEC-2026-0374`** (`basic-toml` غير مُصان، لا ترقية إصلاحية): يصل فقط
  عبر macros التوليد i18n-embed-fl/i18n-embed-impl (خلف age) — تبعية بناء لا تشحن
  شيئاً إلى الثنائي ولا تحلل أي مدخلات لنا. في `audit.toml` إلى جوار rsa/chrono.

### 2026-12-07 — أمن: إغلاق استثناء `/status` في بوابة قنوات الطلب (qr/kiosk) + توحيد الوثائق

- **`rbac/app_type.rs`**: حذف الاستثناء الذي كان يسمح بـ POST على أي مسار طلبات
  **يحتوي** `/status` (وليس ما ينتهي به فقط) لأجهزة qr/kiosk — استثناء يناقض تعليقه
  الخاص («ارفض كل POST تحت `/orders/{id}/…`») ولم يعد له مسار شرعي بعد أن صار
  الاقتراع `GET /device/orders/{id}/status` في القناة العامة. القاعدة الآن: POST على
  `/orders` فقط (الإنشاء)، وكل ما أعمق منه مرفوض — لا يمكن لمسار مستقبلي يمرّ عليه
  `/status` أن يعيد فتح الطفرات صامتاً. اختبار وحدة يحرس الحالات الثلاث (status /
  status/… / status-history). وجدها تدقيق خارجي لأرشيف v1.4.0 وأكّدناها على `main`.
- **توحيد الوثائق** بعد التحقق من كل رقم من الكود: README (44 وحدة + 134 مولّدة +
  29 تكامل في فهرس الوثائق، ترحيلات 0001–0019)، IMPROVEMENT-PLAN §0/§1.1 (الأرقام
  نفسها) و§7.5 (G3 الاستعادة الموجّهة **منفذة** لا «ينقصها الزر»)، REMAINING-WORK §5
  (الاستعادة الحية زر موجّه واليدوية مسار بديل §5.3)، ولافتة «لقطة تاريخية» على
  STATUS.md (v1.0، 2026-12-03) توجّه للحالة الحية في §8.2. عدّ E2E دُقق بـ
  `playwright test --list`: **64 في 21 ملفاً** (19 spec + setup/seed) — أرقام
  TESTING.md كانت صحيحة.

### 2026-12-07 — C4: تكامل خدمة Windows (`winsvc`) وبوابة windows-check في CI

- **`--features winsvc`** (Windows فقط): `ros-server` يعمل كخدمة Windows حقيقية —
  `try_service_dispatch` يميّز إطلاق الـSCM عن الطرفية عند الإقلاع؛ `Stop/Shutdown`
  يغذّي **نفس مستقبل الإطفاء** الذي يستخدمه Ctrl-C/SIGTERM (تصريف متطابق في العالمين)،
  وStartPending/Running/Stopped تُبلَّغ بمهلة سخية (120 ث) لأن تهيئة embedded-PG قد
  تنزّل الأرشيف أول مرة. refactor: كل جسم `main` صار `run_server(shutdown)` مُعامَلاً
  بمستقبل إطفاء `Send + 'static`.
- **مهمة `windows-check` (windows-latest/MSVC)** في CI: `cargo check --features winsvc`
  ثم `--features winsvc,embedded-pg` — البوابة التي تُبقي مسارات Windows-فقط مترجمة
  (التحقق العابر محلياً محجوب بحلقة ring/المينغو). الفحوص في `--locked` وبلا ربط.
- الوحدة `src/winsvc.rs` ضمن الثنائي (لا يمكن للمكتبة استدعاء main)، بواجهة
  windows-service 0.8 الموثقة (dispatcher + control handler + transitions).

### 2026-12-07 — C4: PostgreSQL مدموج خلف ميزة `embedded-pg` (أول لبنة من المثبّت)

- **`ROS_EMBEDDED_PG=true`** في بناء `--features embedded-pg`: الخادم ينزّل أرشيف
  PostgreSQL 17 (theseus، تنزيل أول تشغيل ثم تخزين)، يشغّل initdb في
  `ROS_EMBEDDED_PG_DATA_DIR`، يرفع المثيل على منفذ OS-عشوائي loopback، ينشئ القاعدة التي
  يسميها `ROS_DATABASE_URL` إن لم تكن موجودة، ويعيد توجيه الاتصال إليه — بيانات الاعتماد
  والاسم يبقيان من العنوان، وكلمة السر تولَّد إن غابت (لا تُطبع أبداً). `setup()`
  يتخطى التنزيل والتهيئة إن كانا منجزين، و`stop()` يُستدعى في الإطفاء الرشيق.
- **مُحقَّق دخانياً محلياً:** إقلاع كامل حتى `/system/health` أخضر على مثيل مدموج ببيانات
  دائمة. محكومة بميزة فلا تتأثر بنية CI الافتراضية؛ و`cargo check --features embedded-pg`
  صار خطوة في مهمة sqlx-offline كي يبقى المسار مترجماً.
- التبعية `postgresql_embedded 0.22` بخيار `tls-rustls-ring` (لا openssl في الرسم البياني)
  — اتساقاً مع TLS الخاص بنا وبهدف المثبّت Rust-خالص.

### 2026-12-06 — P9: تشفير نسخ الوجهات بـ age (اختياري، بعبارة من البيئة)

- **`ROS_BACKUP_COPY_PASSPHRASE`** (اختياري): عند ضبطها تُكتب كل نسخة توزَّع إلى وجهات
  USB/NAS كملف **age** (`<filename>.age` — ترويسة `age-encryption.org/v1`، تشفير عبارة
  عبر scrypt) عبر `age::Encryptor::with_user_passphrase`؛ والبصمة المسجلة لكل نسخة
  صارت بصمة **البايتات المسافرة فعلاً** (الملف المشفّر). النسخة المحلية الأساسية تبقى
  SQL صريحاً كي يعمل التدريب والاستعادة الموجّهة بلا تغيير، وفقدان العبارة يعني فقدان
  الأرشيفات — تحذير واضح يظهر مع شارة التفعيل في الواجهة (`copy_encrypted` مضاف
  لـ`BackupSchedule` دون إعادة العبارة نفسها أبداً).
- **اختبار تكامل جديد** `encrypted_destination_copies_use_age`: يثبت وجود `.age` بترويسة
  age الصحيحة، وخلو الوجهة من نسخة صريحة، وبقاء الأساسية dump سليماً، وأن الجدولة تبلّغ
  بالتشفير (29 تكامل).
- ترجمة age 0.13 (Rust خالص — بلا C toolchain لمسار المثبّت) + secrecy 0.10.

### 2026-12-06 — تقليم نسخ الوجهات، وعميل PG في CI ليختبر فريق النسخ فعلاً

- **حذف أرشيف (من الواجهة أو بالاحتفاظ) يقتل نسخ الوجهات أيضاً:** الحذف كان يلغي صفوف
  `backup_copies` (تتساقط بالـFK) ويترك **الملفات** على USB/NAS إلى الأبد — مساعد مشترك
  `remove_backup_files` يحذف الأرشيف الأساسي وكل نسخة ناجحة (`<وجهة>/<filename>`) قبل حذف
  الصف، ويستخدمه الحذف اليدوي والتقليم المجدول على السواء. اختبار `backup_lifecycle` يُنشئ
  وجهة مؤقتة ويثبت أن النسخة وُجدت بعد التوزيع ثم اختفت مع الحذف.
- **CI يشغّل اختبارات النسخ بدل تخطيها:** مهمتا server وcoverage تثبّتان
  `postgresql-client-17` من مستودع PGDG (عميل ubuntu الافتراضي 16 و`pg_dump` يرفض خادم
  أحدث) وتضبطان `ROS_PG_DUMP/ROS_PSQL` — فاختبارات دورة النسخ والتدريب والاستعادة الموجّهة
  أصبحت تعمل وتُحتسب في التغطية بدل التخطي الصامت الذي أخفى سابقاً عيب 500 قائمة النسخ.
- **اكتشافان مغلقان في التثبيت:** استخداما `taiki-e/install-action@v2` تحت مفاتيح `name:`
  كانت خارج تثبيت الـSHA — الآن 26/26 مربوطة بالكامل.

### 2026-12-06 — C1: الاستعادة الموجّهة من الواجهة (زر واحد بدل psql يدوي)

- **`POST /system/backups/{id}/restore`** (`system.backup` + سبب مكتوب إلزامي): بوابة بصمة
  SHA-256 على الأرشيف → **نسخة أمان إلزامية** للقاعدة الحالية (`kind='pre_restore'` — ترحيل
  0019 يوسّع القيد) → استعادة مسرحية بنفس آلية التدريب (النواة المستخرجة `restore_into_scratch`
  بين التدريب والاستعادة) → تدقيق المخطط/الجداول/المستخدمين → **تبديل ذرّي بالأسماء**:
  إنهاء الاتصالات، القاعدة الحالية إلى `ros_pre_restore_<ts>` (تبقى كحارس)، المسرحية إلى
  الاسم الحي → سجل استعادة في القاعدة الجديدة + تدقيق `system.restore` → الاستجابة تطلب
  إعادة تشغيل الخادم (`restart_required`). أي فشل قبل التبديل يترك القاعدة الحية شمعة،
  وفشل منتصف التبديل يتراجع بالاسم تلقائياً؛ ومحاولة ما قبل التبديل تُكتب أولاً كأثر صادق
  يبقى مع نسخة الحارس لو سقطت العملية.
- **الواجهة:** زر «استعادة مباشرة» لكل أرشيف مكتمل بحوار سبب-إلزامي (نمط إلغاء الفاتورة)
  وترجمات ar/en/fr؛ حُذف مفتاح `restoreNote` القديم الذي كان ينص على أن الاستعادة «لا تُعرض
  عبر API» — عفا عن الصواب مع هذا اليوم.
- **اختبار تكامل جديد** `guided_restore_swaps_the_live_database`: بيانات قبل النسخة وبعدها،
  الاستعادة، ثم قاعدة حية جديدة ترى الحالة السابقة فقط، ووجود قاعدة الحارس، وصف السجل
  `passed/kind=restore` (28 تكامل؛ 178 وحدة؛ 6 خصائص).
- **نقطة علم:** `sqlx::migrate!` لا يعيد البناء عند إضافة ملف ترحيل — `touch` ضروري بعد
  إضافة 0019 وإلا بقي التضمين قديماً.

### 2026-12-06 — C1: الخادم يخدم الواجهات وسجلات دوّارة، وتثبيت سلسلة الأدوات (المرحلة A تكتمل)

- **استضافة الواجهات من الخادم (`ROS_WEB_DIR`)** — أول لبنة من المثبّت المتكامل (P1): عند
  ضبط المجلد تُخدم الحِزم المبنية تحت بادئاتها (`/admin/` `/pos/` `/kds/` `/qr/` `/kiosk/`)
  مع `index.html` كـ SPA-fallback، و`/` يحوّل إلى الإدارة، والحزم الغائبة تُبقي سلوك 404
  JSON — اختبار تكامل جديد يغطيها كلها (27 تكامل). التطبيقات الخمسة تبني بـ `base: './'`
  كي لا تتصادم أصولها تحت أصل واحد، وشاشات الدخول تُعبّئ عنوان الخادم مسبقاً من الأصل نفسه
  في بناءات الخدمة (`import.meta.env.DEV` يحفظ افتراضي التطوير).
- **سجلات دوّارة اختيارية (`ROS_LOG_DIR`)**: ملف `ros-server.log.YYYY-MM-DD` بجانب الطرفية
  بفلتر EnvFilter واحد يغلف المصَّارين (نقطة علم: `fmt::Layer` بلا `with_env_filter` في
  tracing-subscriber 0.3 — الفلتر طبقة مستقلة). مُختبَرة دخانياً؛ المثبّت سيضبطها لاحقاً.
- **سلسلة الأدوات مثبتة (إغلاق بقية المرحلة A):** كل الـ actions في CI مربوطة بـ SHA مع
  تطبيق الترقيات الأربع الكبرى (checkout v7 · setup-node v6 · cache v6 · upload-artifact v7)
  ومهلات صريحة للمهام الخمس الناقصة؛ `rust-toolchain.toml` (1.100.1) و`.nvmrc` (22) و
  `packageManager`؛ **أول Cargo.lock لأغلفة Tauri الثلاثة — وترجمت من أول فحص** (اكتشاف
  C4 المبكر جاء فارغاً من المفاجآت)؛ `[profile.release]` بصيغة المنتج (fat LTO · codegen
  units 1 · strip).
- **التبعيات الكبرى الأربع:** rand 0.10 (انتقلت الخصائص: التعبئة عبر `RngExt::fill` — موضع
  وحيد لتوكن الجهاز/الجلسة) · sha2 0.11 · base64 0.23 · reqwest 0.13 (تطوير فقط) — 178
  وحدة + 27 تكامل + 6 خصائص خضراء، و`React 19` بقي مؤجلاً بالخطة.
- **تراكم Dependabot انحل:** كل الـ 13 PR مغلقة — 8 طُبّقت مباشرة على main (4 تبعيات + 4
  actions)، 3 أغلقها Dependabot تلقائياً بعد إصلاحنا لها، و2 (React 19) أُغلقتا مؤجلتين
  بقرار الخطة. المفتوح الآن: **صفر**.

### 2026-12-06 — دفعة عيوب المنتجي (المرحلة B): أمان وصدق واجهات الزبون والإعدادات

- **التبعيات الأمنية:** `happy-dom` 15→21 (تنبه RCE حرجة VM-context-escape في بيئة Vitest؛
  14/14 أخضر) و`jsonwebtoken` 9→**12** (تنبيه type-confusion/auth-bypass؛ المُنشئات صارت
  fallible في v12، وميزة `rust_crypto` لـ HS256 — مكدس Rust خالص يُسهّل بناء مثبّت Windows
  لاحقاً؛ rsa صار تبعية غير مستعملة موثقة في `audit.toml` وتنبيه Dependabot أُطفئ بتبرير).
- **قناة الزبون (QR/Kiosk):** كانتا تُبنيان **بلا أي CSS** (كل أصناف `ros-*` ميتة في dist) —
  الآن تستوردان ورقة `@ros/ui`؛ العملة من الخادم (`DeviceMenu.currency` — 135 توليداً) بدل
  SAR مثبتة؛ خطأ الإرسال يُعرض الآن بلوحة `role="alert"`؛ زر Retry يعيد الفحص بدل تسجيل
  جهاز pending جديد كل ضغطة؛ الـ overlay بـ `role="dialog"`/`aria-modal`/Escape؛ وحُذف
  `clearDevice` الميت وأُعلنت `@ros/types`+`@ros/ui` (كانتا phantom).
- **العملاء الثلاثة:** "تحقق من الاتصال" أصبح يفحص عبر `probeServer` الجديدة **قبل** الحفظ —
  فحص فاشل لم يعد يمسح عنوان الخادم المخزن (وعد الشاشة السابق كان كاذباً)؛ شاشة الأجهزة
  تُشتق `APP_TYPES` من النوع المولَّد وأصبح بإمكانها تجهيز `qr`/`kiosk` (كانتا غائبتين).
- **الخادم fail-closed:** production يرفض سرّ JWT وكلمة المالك **المنشورتين** حتى لو وُضعتا
  صراحةً (مستودع عام = السر معروف)، ويفرض حد 10 أحرف الموثق لكلمة المالك (استثناء مسار
  المعالج) — اختباران جديدان (الوحدة 178).
- **تحذيرات الإعداد لا تضيع بعد الآن:** تُجمَع أثناء التحميل وتُطبع بعد تهيئة logging (كانت
  تُطبع قبل وجود مشترك سجلات، ومنها تنبيه السر غير الآمن).
- **نسخ احتياطي:** اسم الأرشيف يضم ميلي‌ثانية (تصادم تكة الجدول مع نقرة يدوية سابقاً)، وتدريب
  الاستعادة يمرر عنوان القاعدة المؤقتة لـ psql **بلا كلمة مرور على argv** (PGPASSWORD كما كان).
- **عيب قائم مُكتشف من الاختبار نفسه:** نسخة احتياطية بلا وجهات إضافية جعلت
  `GET /system/backups` يرجع **500** (`json_agg` NULL يكسر فكّ `#[sqlx(json)] Option`) —
  `COALESCE(..., 'null'::json)` يحفظ شكل الأسلاك ويفكّ بنظافة.
- **التحقق:** وحدة 178 · تكامل 26 · **e2e 64/64** · fmt · clippy -D warnings · knip · lint ·
  typecheck (5) · build qr+kiosk بملفي CSS في dist.

### 2026-12-06 — حوكمة المستودع، اعتماد قرارات المنتج، وتوثيق الخارطة v1.2 (دفعة وثائقية)

- **دُفعت 82 commits كانت محلية فقط** إلى GitHub (`0935f6a..55ab07a`) مع الوسم
  `v1.4.0-baseline` — لم يعد التحقق (176 وحدة + 26 تكامل + 6 خصائص + ترقية + 14 Vitest +
  64 e2e) معتمداً على جهاز واحد.
- **حمايات GitHub على المستودع العام:** Secret Scanning + Push Protection +
  Dependabot security updates مفعّلة، و`protect-main` أصبح يطلب الفحوص السبعة
  (server · sqlx-offline · supply-chain · web · e2e · security-audit · coverage).
- **قرارات مالك معتمدة (P-series في DECISIONS.md):** P1 (المثبّت المتكامل وضع افتراضي —
  ADR-007 صار Accepted) · P2 (TLS تلقائي بلا استثناء HTTP) · **P7** (استرجاع قفل الأجهزة:
  كود لمرة واحدة + `/setup/recover` — يسد اكتشاف التدقيق أن صفر أجهزة معتمدة يمنع كل دخول)
  · **P8** (الترخيص يبقى Proprietary اتساقاً مع D1) · **P9** (تشفير النسخ age اختياري موصى به).
  تبقى P3–P6 وW4 معلّقة.
- **IMPROVEMENT-PLAN v1.2:** تحديث الحالة والأرقام، تصحيح ادعاء "وضع Docker موجود"
  (compose يوفّر PostgreSQL فقط)، وإضافة §8.2 بتفصيل محطات التنفيذ A / B / C1–C4 / D
  ونتائج التدقيق المنتجي الثلاثي.
- **توثيق انحرافي مصحَّح:** README (خمسة تطبيقات بدل ثلاثة، ترحيلات 0001–0018، قائمة
  وحدات الخادم الحالية، أوامر `dev:kds/qr/kiosk`، أعداد الاختبارات، قائمة CI السبعية،
  قناة QR/Kiosk v1.1) · TESTING (42+134 وحدة، مواصفات e2e الإضافية) · REMAINING-WORK
  (64/64) · OPERATIONS (منافذ 5176/5177) · DECISIONS (العنوان D-1…D-27 وترتيب D-21/D-22).

### 2026-12-06 — قيد تدقيق الإعدادات داخل معاملة الحفظ

- **`audit::record` صار عاماً على `Executor`:** يقبل `&PgPool` كما قبل (كل مواضع النداء الأخرى
  بلا تغيير) ويقبل أيضاً `&mut PgConnection`، فصار حفظ الإعدادات يكتب قيده داخل نفس المعاملة.
- **`settings.rs`:** `record(&mut *tx, …)` قبل `tx.commit()` — إما أن يُثبت الصف والقيد معاً أو
  يُلغيان معاً، فلا يمكن أن يبقى تغيير بلا أثر تدقيق لو سقط الخادم بينهما. وفشل كتابة القيد صار
  يُرجع الإعدادات كما كانت بدل أن يترك حفظاً ناجحاً باستجابة خطأ.
- **التحقق:** `cargo fmt --check` · `clippy --all-targets -D warnings` · `cargo machete` · وحدة 176 ·
  تكامل 26 · خصائص 6 · ترقية 1 · `check:types` (134).
- **لم يُشغّل:** `cargo deny` — بروكسي `127.0.0.1:18888` غير متاح، و`--offline` يفشل في حل
  `linux-raw-sys` غير الموجود في المخزن المحلي.

### 2026-12-06 — ترتيب حتمي لسجل التدقيق عند تساوي الوقت

- **`/audit-logs`:** `ORDER BY occurred_at DESC, id DESC` — صفوف بنفس الميكروثانية كانت بلا ترتيب
  محدد، فصفحة قد تعيد صفاً وآخرى تفقده. `id DESC` كسر تعادل ثابت (عشوائي بترتيبه لكنه لا يتغير).
- **اختبار تكاملي جديد:** `audit_pages_are_stable_when_timestamps_tie` يُدخل خمسة صفوف بنفس
  `occurred_at` ثم يقرأها على ثلاث صفحات ويقارن بالترتيب المتوقع كاملاً.
- **الاختبار السابق لم يعد يهتز:** بعد حفظين متتاليين، صار يجد قيد الحفظ الثاني **بمحتواه**
  (`after.legal_name`) لا بموضعه `items[0]`، ويتحقق وحده من أن الأزمنة غير تصاعدية — لأن تساوي
  الزمن يجعل ترتيب الصفين حتمياً لكن غير زمني.
- **مراجعة الـcommit السابق:** قراءة الصف بعد الـcommit لتغذية `after` كانت قد تُفشل الطلب قبل كتابة
  التدقيق فيضيع القيد؛ صار الصف من `UPDATE … RETURNING` داخل نفس المعاملة، فلا قراءة لاحقة ولا
  نافذة يفوت فيها `after`. (يبقى `record` خارج المعاملة كما في بقية الشيفرة — سلوك قائم موثق.)
- **التحقق:** وحدة 176 · **تكامل 26** · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `check:types` ·
  `typecheck` (5) · `build` (5) · `lint` · `knip` · `vitest 14/14` · **e2e 64/64**.

### 2026-12-06 — سجل تدقيق الإعدادات يحمل قبل/بعد كاملين

- **`settings.rs`:** سجل `settings.updated` صار يكتب البنتين الكاملتين (`before` = الصف كما كان،
  `after` = الصف المحفوظ بعد القراءة من القاعدة) بدل كائن `after` مبني يدوياً ينقصه الاسم القانوني
  والعنوان والهاتف والبريد — حذفٌ لتكرار قائمة الحقول وسدٌّ لفعجوة في التدقيق معاً.
- **الاختبار التكاملي `tax_inclusive_pricing_and_balanced_invoice`:** حفظان متتاليان يغيّران الاسم
  القانوني فقط، ثم asserts على `after` (الحقول الأربعة) و`before` (القيمة السابقة) في `/audit-logs`.
- **التحقق:** وحدة 176 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `check:types` ·
  `typecheck` (5) · `build` (5) · `lint` · `knip` · `vitest 14/14` · **e2e 64/64**.

### 2026-12-06 — اختبار e2e لشاشة الإعدادات

- **`e2e/specs/settings.spec.ts` جديد:** يفتح `#settings`، يملأ الاسم القانوني والعنوان والهاتف
  والبريد، يحفظ من نموذج الإعدادات (زر الحفظ الأول — لجدول النسخ الاحتياطي زر «حفظ» آخر)،
  ثم يعيد التحميل ويثبت أن القيم الأربع عادت من الخادم.
- **مشروع Playwright مستقل:** `settings` يعتمد على `setup` ويستعمل نفس جلسة الإدارة؛ لا يلمس إلا
  هذه الحقول الأربعة، فلا يؤثر على ما تقرأه المشاريع اللاحقة (الاسم/العملة/الضريبة).
- **المجموع الآن 64/64** في 19 ملفاً؛ و`docs/TESTING.md` يحمل صف الاختبار الجديد.

### 2026-12-06 — تنظيف تكرار ما بعد التوليد + حقول الجهة في الإعدادات

- **`settings.rs`: بنية واحدة للقراءة والكتابة.** حُذفت `UpdateSettingsBody` العشرة حقول وأصبح
  `PUT /system/settings` يستقبل `Settings` نفسها (`Deserialize` على نفس البنية)، فلم يبقَ نسختان
  من العقد تتباعدان؛ و`tax_rate` يُفكَّك كنص عشري مباشرة بدل `String` ثم `parse`.
- **حُذف `screens/settings/types.ts`:** كان ملفاً بسطر واحد يعيد التصدير؛ الشاشتان تستوردان من
  `@ros/types` مباشرة.
- **`DeviceOrderResult` اليدوية حُذفت** من عميلَي qr/kiosk: `/device/orders` يعيد `Order` المولّدة
  كاملة أصلاً (`CreateOrderResult.payload: Order`).
- **شاشة الإعدادات تعرض حقول الجهة:** الاسم القانوني · العنوان · الهاتف · البريد، بمفاتيح جديدة
  في ar/en/fr، وكل حقل فارغ يُرسل `null`. وحُدّثت العبارة السفلية التي كانت تصف المرحلة ٣.
- **التحقق:** وحدة 176 · تكامل 25 (يشمل حفظ الإعدادات) · خصائص 6 · ترقية 1 · `fmt` ·
  `clippy -D warnings` · `check:types` · `typecheck` (5) · `build` (5) · `lint` · `knip` ·
  `vitest 14/14` · **e2e 63/63**.

### 2026-12-06 — بوابة `knip` للكود الميت والاعتماديات

- **`knip` 6.52.0** مع `npm run knip` وخطوة CI بعد `lint`، و`knip.json` يعرّف
  `tools/loadtest` و`tools/print-agent` كمداخل (أدوات مستقلة موثقة، ليست كوداً ميتاً).
- **اعتمادية غير معلنة:** `lucide-react` كان مستورداً مباشرةً في `apps/admin` و`apps/kds` بينما
  تعلنه `@ros/ui` وحدها؛ أُضيف إلى حزمتيهما.
- **كود ميت حُذف:** تصدير `REPORTS` (محلي في `ReportPicker`)، و`setServerUrl`/`orderDetails`/
  `DeviceOrderLine`/`MenuCategory`/`MenuModifier` في عميلَي qr وkiosk، وكتلة إعادة تصدير أنواع
  غير مستعملة أسفل `apps/pos/src/App.tsx`، وثابتا `E2E_DB_NAME`/`E2E_ADMIN_DATABASE_URL` من
  `e2e/env.ts` (يبقيان متغيرَي بيئة يقرأهما `ensure-db.mjs`).
- **التحقق:** `knip` بلا ملاحظات (تشغيل كامل بلا كاش) · `typecheck` (5) · `build` (5) · `lint` ·
  `vitest 14/14` · **e2e 63/63**.

### 2026-12-06 — توليد DTOs الإعدادات والمقاييس من Rust

- **`server/src/settings.rs`:** بنية `Settings` (`sqlx::FromRow` + `Serialize` + `ts_rs::TS`) تحل محل
  `SettingsRow` ودالة `to_json` المكرّرة: عشرة حقول، `tax_rate` نص عشري عبر `money::decimal_string`
  و`locale` اتحاد `ar|en|fr`. JSON الرد وسجل التدقيق لم يتغيرا.
- **`server/src/host.rs`:** `snapshot()` صار يُعيد `HostSnapshot` مع `HostLoadAverage` و`HostDisk`
  بدل `serde_json::Value`، و`system/metrics.rs` يبني `Metrics` مع `MetricsDevices` ·
  `MetricsBackups` · `MetricsPrintJobs` · `MetricsLedger`؛ و`host` يبقى `null` إن فشل الالتقاط.
- **`packages/types/src/index.ts`:** تسعة تصديرات جديدة (الآن 134 توليداً).
- **`apps/admin/screens/settings/types.ts`:** إعادة تصدير `Settings` و`Metrics` المولّدين بدل الواجهتين
  المحليتين — وظهر أخيراً `legal_name`/`address`/`phone`/`email` التي كان الخادم يرسلها ولا يعرفها العميل.
- **التحقق:** توليد 134/134 · وحدة 176 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` ·
  `machete` · `check:types` · `typecheck` (5) · `build` (5) · `lint` · `vitest 14/14`.

### 2026-12-06 — ترقية Vite 8 (فرع `chore/vite-8`)

- **`vite` 6.0.3 → 8.4.1** في التطبيقات الخمسة (admin · pos · kds · qr · kiosk)، مع
  **`@vitejs/plugin-react` 4.3.4 → 6.3.1** (النسخة التي تدعم Vite 8).
- **بلا تغيير إعدادات:** `build.target = 'es2022'` والمنافذ الثابتة وبقية خيارات
  `vite.config.ts` كما هي؛ الفرق في `package-lock.json` فقط.
- **`vitest` 2.1.9 → 5.1.2:** النسخة القديمة كانت تجرّ Vite 5 خاصاً بها (ثلاث نسخ متداخلة في
  `node_modules`)؛ ترقيتها وحّدت الشجرة على **Vite 8.4.1 واحد** وأزالت 31 حزمة، والاختبارات
  الـ14 تمر كما هي بلا تعديل إعداد.
- **التحقق:** `typecheck` (5) · `build` (5) · `lint` · `vitest 14/14` · **e2e 63/63**
  (قاعدة `restaurant_os_e2e` أُعيد إنشاؤها، وكروم المثبّت كقناة للمتصفح).

### 2026-12-06 — توليد فيض جهاز QR/Kiosk من Rust

- **`server/src/orders/device_wire.rs` جديد:** `DeviceMenu` مع `DeviceMenuCategory` ·
  `DeviceMenuItem` · `DeviceMenuModifier` · `DeviceMenuLink`، و`DeviceOrderStatus`. `menu()` تقرأ
  الصفوف في هذه البنى مباشرةً بدل بناء `serde_json::Value` لأصناف/منتجات/إضافات/روابط،
  و`price::text AS price` يبقى كما هو.
- **`DeviceOrderStatus.status/order_source` صاروا enums حقيقية:** `OrderStatus` و`OrderSource`
  (المولّدان مسبقاً من CHECK في المخطط) بدل نصّين حرَّين.
- **تطبيقا `qr` و`kiosk`:** واجهات القائمة المحلية استُبدلت بإعادة تصدير الأنواع المولّدة من
  `@ros/types` (نفس الأسماء `MenuBundle`/`MenuItem`/… كي لا تمس الشاشات).
- **`packages/types/src/index.ts`:** ستة تصديرات جديدة (الآن 123 توليداً).
- **التحقق:** توليد 123/123 · `typecheck` (5 تطبيقات) · `build` (5) · `lint` · `vitest 14/14` ·
  وحدة 164 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة X/Z والنظام والأجهزة والمدفوعات من Rust

- **`server/src/reports/wire.rs`:** أُضيف `FinWindowReport` (تقرير X وإيصال Z) و`ZReport`
  (سجل الإقفال)؛ `financial.rs` يبني البنتين بدل `json!`، و`payments_by_method` صار
  `BTreeMap<String, String>` كما في تقارير المركز. قائمة Z صارت تُعيد `invoice_from`/`invoice_to`
  اللذين وعد بهما العقد اليدوي وكان الاستعلام لا يجلبهما.
- **`server/src/system/wire.rs` جديد:** `Health` — `status` اتحاد `ok|degraded` و`uptime_secs` رقماً.
- **`server/src/rbac/wire.rs` جديد:** `Device` و`AuditLogEntry`؛ قائمتا `/devices` و`/audit-logs`
  تقرآن البنتين مباشرة بـ`sqlx::FromRow` بدل بناء `serde_json::Value` لكل صف.
- **`server/src/payments/wire.rs` جديد:** `PaymentMethod` و`PaymentResult` (برد `replayed`).
- **تصحيح للعقد اليدوي:** `Device.app_type` صار يشمل `qr` و`kiosk` (وهما يُقبلان في
  `/devices/register` ويُخزنان فعلاً) بدل الست قيم الناقصة.
- **`packages/types/src/index.ts`:** حُذفت سبع واجهات يدوية وأُعيد تصدير المُولّد (الآن 117 توليداً).
- **التحقق:** توليد 117/117 · `typecheck` (5 تطبيقات) · `build` (5) · `lint` · `vitest 14/14` ·
  وحدة 158 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة ledger/backup من Rust

- **`server/src/ledger/wire.rs` جديد:** `LedgerAccount` · `JournalLine` · `JournalEntry` ·
  `TrialBalanceRow` · `TrialBalance` · `LedgerPeriod`، تُصدَّر إلى `packages/types/src/generated/`.
  `coa`/`journal`/`trial_balance`/`periods` تبني هذه البنى بدل `json!` (المال ما زال `money()`).
- **`server/src/backup/wire.rs` جديد:** `BackupRecord` · `BackupCopy` · `BackupCreated` ·
  `BackupSchedule` · `BackupDestination` · `RestoreDrill` · `RestoreDrillDetails` ·
  `RestoreDrillVerification` (رد فحص الاستعادة) · `PitrStatus` مع `PitrArchiver`/`PitrDrills`.
  `copies` و`details` يُفكَّكان مباشرةً من أعمدة JSON بـ`#[sqlx(json)]` بدل `serde_json::Value`.
- **ستة enums حقيقية:** `LedgerAccountType` · `LedgerEntrySourceType` · `BackupKind` ·
  `BackupStatus` · `BackupCopyStatus` · `RestoreDrillStatus` — كلها `sqlx::Type` مع
  `type_name = "TEXT"` ومطابقة لـCHECK في المخطط، مع اختبارين يحرسان نوع الأعمدة.
- **تصحيحان للعقد اليدوي:** `PitrStatus` صار يحمل `archive_command` و`archiver` اللذين كان
  الخادم يرسلهما دائماً، و`RestoreDrill.details` صار `{ problems, verified_schema_version }`
  بدل `{ problems? }` التخميني.
- **`packages/types/src/index.ts`:** حُذفت 14 تعريفاً يدوياً وأُعيد تصدير المُولّد (الآن 110 توليداً).
- **التحقق:** توليد 110/110 · `typecheck` (5 تطبيقات) · `build` (5) · `lint` · `vitest 14/14` ·
  وحدة 151 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة hr/customers من Rust

- **`server/src/hr/wire.rs` جديد:** `Employee` (مع `username` من الحساب المرتبط و`hire_date` تاريخاً)
  و`Customer`، تُصدَّر إلى `packages/types/src/generated/`. `employees.rs` و`customers.rs` تقرأ
  صفوف القوائم وردود الإنشاء/التحديث في هاتين البنتين بدل `EmployeeRow`/`CustomerRow` المحليتين
  (نفس الحقول ونفس الترتيب، فلا تغيير على JSON).
- **لا enums هنا بقصد:** أعمدة `employees`/`customers` بلا مجموعات قيم مغلقة في المخطط، فلا قيمة
  تفرض enum؛ الحقول النصية تبقى `String`/`Option<String>` كما هي.
- **`packages/types/src/index.ts`:** حُذفت `Employee` و`Customer` اليدويتان وأُعيد تصدير المُولّد
  (الآن 87 توليداً).
- **التحقق:** توليد 87/87 · `typecheck` (5 تطبيقات) · `build` (5) · `lint` · `vitest 14/14` ·
  وحدة 126 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة kds/printing من Rust

- **`server/src/kds/wire.rs` جديد:** `KdsStation` · `KdsTicketItem` و`KdsTicket` (الرأس + بنوده)
  مع `ts_rs::TS`، تُصدَّر إلى `packages/types/src/generated/`. `tickets.rs` يجمع البنود داخل
  الرؤوس مباشرة بدل تحويل كل تذكرة إلى `serde_json::Value` وإدراج `items` يدوياً.
- **`server/src/printing/wire.rs` جديد:** `PrintJob` (سبول الـ17 حقلاً) · `PrintJobLease`
  (الحمولة base64 ومدى الحجز) · `PrintJobClaim` (رد `POST /print/jobs/claim`).
- **أربعة enums حقيقية بدل نصوص:** `KdsTicketStatus` · `KdsItemStatus` · `PrintJobKind` ·
  `PrintJobStatus` — `sqlx::Type` مع `type_name = "TEXT"` لأن أعمدة المخطط محمية بـCHECK
  (و`print_jobs_status_check` في 0014 هو بالضبط المجموعة الثمانية)، مع اختبارين يحرسان نوع الأعمدة.
  `KdsTicket.order_type` صار `OrderType` المُولَّد مسبقاً بدل نص.
- **`ClaimedJob.kind` صار `PrintJobKind`** في `printing/spool.rs` (يُفكَّك من `p.kind` في
  استعلام الحجز بـ`sqlx::FromRow`)، والمُرسِل المباشر/وكيل LAN لا يتعامل مع نص حر.
- **تصحيحان للعقد اليدوي:** `PrintJob.kind` صار يحتمل `x_report` (يقبله CHECK منذ 0004)،
  و`PrintJob` يحمل الحقول السبعة التي كان الخادم يرسلها أصلاً (`station_id` · `requested_by` ·
  `printed_at` · `cancelled_at` · `claimed_by` · `claimed_at` · `lease_expires_at`).
- **`packages/types/src/index.ts`:** حُذفت أربع واجهات يدوية وأُعيد تصدير المُولّد (الآن 85 توليداً).
- **التحقق:** توليد 85/85 · `typecheck` (5 تطبيقات) · `build` (5) · `lint` · `vitest 14/14` ·
  وحدة 124 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة reports من Rust (`ReportsOverview` · `ReportPayload`)

- **`server/src/reports/wire.rs` جديد:** كل ما ترسله مسارات التقارير كبنى مع `ts_rs::TS`،
  تُصدَّر إلى `packages/types/src/generated/`: تغذية لوحة التحليلات كاملة (`ReportsOverview` مع
  `ReportsKpis` · `ReportsMonthlyPoint` · `ReportsCompletion` · `ReportsTopItem` · `ReportsCategory`)
  وتقارير المركز الستة (`SalesReport` · `ProductsReport` · `HoursReport` · `InventoryReport` ·
  `PurchasesReport` · `FinancialReport`) مع صفوفها وإجمالياتها و`ReportPeriodTotals`،
  و`ReportGrouping` (`day`/`month`).
- **وسم `report` صار حرفياً في TS:** `#[ts(type = "\"sales\"")]` (وهكذا للبقية) فتبقى
  `ReportPayload` اتحاداً مميَّزاً كما كانت يدوياً، بدل `report: string` الذي كان سيكسر التضييق.
- **`reports/sales.rs` و`center/*` تبني البنى بدل `json!`:** الإجماليات من
  `PeriodTotals::into_wire`، و`payments_by_method` صار `BTreeMap<String, String>` (مرتّبة كما كان
  `ORDER BY pm.code`)؛ `group_by` يُحلَّل مرة واحدة في `parse_grouping` المشتركة بين تقرير المبيعات
  وتصديره. لا تغيير على JSON: كل المبالغ ما زالت `f2`، ولقطات المخزون ما زالت `to_string`.
  `unit` في تقرير المخزون صار `InventoryUnit` (العمود محمي بـCHECK) مع `as_str()` لجداول التصدير.
- **تصحيحان للعقد اليدوي:** `SalesReport` صار يحمل `source` و`by_channel` اللذين كان الخادم يرسلهما
  دائماً ولم يكونا في الواجهة.
- **`packages/types/src/index.ts`:** حُذفت سبع واجهات يدوية وأُعيد تصدير المُولّد (الآن 75 توليداً)؛
  بقي `ReportKey` و`ReportPayload` يدويين لأن ts-rs لا يمثّل الاتحادات.
- **التحقق:** توليد 75/75 · `typecheck` (5 تطبيقات) · `build` (5) · `lint` · `vitest 14/14` ·
  وحدة 112 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة inventory/purchasing من Rust

- **`server/src/catalog/inventory/wire.rs` جديد:** بنى المخزون كما ترسلها المسارات فعلاً مع
  `ts_rs::TS`، تُصدَّر إلى `packages/types/src/generated/`: `InventoryItem` (قائمة `GET /inventory`)،
  `StockMovement` (سجل الحركات)، `ProductIngredient` (وصفة المنتج)، `Warehouse` ·
  `WarehouseStockLevel` · `ItemStock` (أرصدة المستودعات).
- **`server/src/catalog/purchasing_wire.rs` جديد:** `Supplier` · `PurchaseOrder` ·
  `PurchaseOrderLine` · `PurchaseOrderDetail` (رد `GET /purchase-orders/{id}`).
- **أربعة enums حقيقية بدل نصوص:** `InventoryUnit` · `MovementDirection` · `MovementRefType` ·
  `PurchaseOrderStatus` — كلها `sqlx::Type` مع `type_name = "TEXT"` لأن أعمدة القاعدة محمية بـCHECK
  (و`transfer` أُضيف في 0012)، وتُسلسل `snake_case` فتبقى القيم على الشبكة كما هي. اختبارا
  `inventory_enums_read_as_text` و`purchase_order_status_reads_as_text` يحرسان نوع الأعمدة.
- **المعالِجات تبني البنى بدل `json!`:** `items` · `movements` · `ingredients` · `warehouses`
  تقرأ صفوفها بـ`sqlx::FromRow` مباشرة في الأنواع المُولَّدة، و`purchasing` كذلك؛ `get_po` يعيد
  `PurchaseOrderDetail`. لا تغيير على شكل JSON: المال والكميات تبقى نصاً (`decimal_string` = نفس
  `Decimal::to_string`)، وأرصدة `item_stock` تبقى نص SQL كما كانت.
- **`packages/types/src/index.ts`:** حُذفت تسع واجهات يدوية (`InventoryItem` · `StockMovement` ·
  `ProductIngredient` · `Supplier` · `PurchaseOrder` · `PurchaseOrderLine` · `Warehouse` ·
  `WarehouseStockLevel` · `ItemStock`) وأُعيد تصدير المُولّد (الآن 53 توليداً)؛ و`PurchaseOrder`
  صار يحمل `warehouse_id`/`warehouse_name` اللذين كان الخادم يرسلهما أصلاً، و`unit` صار
  `InventoryUnit` بدل `string` حيثما كان الخادم يقصد المجموعة المغلقة.
- **التحقق:** توليد 53/53 · `typecheck` (5 تطبيقات) · `build` (5) · `lint` · `vitest 14/14` ·
  وحدة 90 · تكامل 25 · خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `check:types`.

### 2026-12-06 — توليد شريحة orders من Rust (`Order` · `OrderItem` وأكثر)

- **`server/src/orders/wire.rs` جديد:** كل ما ترسله مسارات الطلبات كـDTOs مع `ts_rs::TS`، تُصدَّر
  إلى `packages/types/src/generated/`: حمولة `Order` الكاملة (رأس + بنود + معدّلات + خصومات +
  مدفوعات + ملاحظات)، `OrderListItem` للسجل، `OrderHistory`/`OrderHistoryEntry` للسجل الزمني،
  و`OrderItem` · `OrderModifier` · `OrderDiscount` · `OrderPaymentRef` · `OrderNote`.
- **خمسة enums حقيقية بدل نصوص:** `OrderStatus` · `OrderType` · `OrderSource` · `OrderItemStatus` ·
  `DiscountType` — كلها `sqlx::Type` مع `type_name = "TEXT"` لأن أعمدة القاعدة محمية بـCHECK
  يحصر قيمها؛ تُسلسل `snake_case` فتبقى القيم على الشبكة كما هي. اختبار `order_enums_read_as_text`
  يحرس نوع الأعمدة الخمسة.
- **`payload.rs` يبني `Order` مُنمَّطاً** بدل `json!` (المال يبقى `decimal_string` = نفس `Decimal::to_string`،
  و`due_total` صار يُحسب في Rust كسابقه)؛ **`queries.rs`** يقرأ `OrderListItem` مباشرة بـ`sqlx::FromRow`
  (`(total - paid_total) AS due_total` في الاستعلام)؛ **`adjustments.rs`** يقرأ السجل الزمني كـ
  `OrderHistoryEntry` (`created_at AS at`). لا tuple طويلة ولا خريطة `Value` بعد اليوم.
- **السجل الزمني يبقى نصياً بقصد:** جدول `order_status_history` بلا CHECK و`split` يسجّل
  `from_status` فارغاً، فتحويله إلى enum يفشل فك الترميز — موثَّق في `wire.rs`.
- **`packages/types/src/index.ts`:** حُذفت التعريفات اليدوية (`OrderStatus` · `OrderType` · `OrderSource` ·
  `Order` · `OrderItem` · `OrderDiscount` · `OrderPaymentRef` · `OrderListItem`) وأُعيد تصدير المُولّد
  (الآن 39 توليداً). صار `modifiers` في `OrderItem` **مطلوباً** لأن الخادم يرسله دائماً (كان اختيارياً خطأً).
- **التحقق:** توليد 39/39 · `typecheck` · `build` · `lint` · `vitest 14/14` · وحدة 74 · تكامل 25 ·
  خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة invoices من Rust (`InvoiceStatus` · `InvoiceItem` · `InvoiceSummary` · `Invoice` · `InvoiceCancellation`)

- **`server/src/invoices/dto.rs` جديد:** البنى التي تُرسل فعلاً في المسارات الثلاثة مع `ts_rs::TS`،
  تُصدَّر إلى `packages/types/src/generated/`. `InvoiceSummary` (صف السجل) يُقرأ الآن مباشرة من الاستعلام
  بـ`sqlx::FromRow` بدل tuple من عشرة حقول، و`Invoice` (المستند الكامل مع بنود الإلغاء) و`InvoiceItem`
  (لقطة بند) يُبنيان كبنى مُنمَّطة بدل `json!` + `.to_string()`.
- **`InvoiceStatus` enum حقيقي:** `sqlx::Type` مع `type_name = "TEXT"` يُفكّك من `invoices.status`
  (الـCHECK يحصر `issued`/`cancelled`)، ويُسصدّر `"issued" | "cancelled"`؛ فحص الإلغاء صار
  `InvoiceStatus::Issued`. اختبار وحدة `invoice_status_reads_as_text` يحرس نوع العمود.
- **رد الإلغاء مُنمَّط أيضاً:** `InvoiceCancellation { cancelled, invoice_number }` بدل `json!`.
- **لا تغيير سلوك على الشبكة:** المال يبقى نصاً (`decimal_string` = `Decimal::to_string`، أي نفس
  منزلتين لعمود `NUMERIC(12,2)`)؛ بنود المستند تُقرأ بـ`SELECT product_name AS name` داخل
  `InvoiceItem` بـ`FromRow` — نفس الحقول ونفس الترتيب.
- **`packages/types/src/index.ts`:** حُذفت `InvoiceSummary`/`Invoice` اليدويتان وأُعيد تصدير المُولّد
  (الآن 25 توليداً)؛ `Invoice` لم يبق مركّباً من `InvoiceSummary` في TS لكن شكله متطابق.
- **التحقق:** توليد 25/25 · `typecheck` · `build` · `lint` · `vitest 14/14` · وحدة 59 · تكامل 25 ·
  خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة shifts من Rust (`ShiftStatus` · `ShiftTotals` · `Shift` · `ShiftSummary`)

- **`server/src/shifts/dto.rs` جديد:** البنى التي تُرسل فعلاً في المسارات الخمسة مع `ts_rs::TS`،
  تصدّر إلى `packages/types/src/generated/`. `Shift` (الحالة الأمامية + الإجماليات الحيّة) يُستعمل في
  `current`/`get`/`open`/`close`، و`ShiftSummary` (بلا ملاحظات/إجماليات، مع `collected_total`) في
  قائمة السجل — بدل واجهة واحدة بحقول اختيارية تخمينية.
- **`ShiftStatus` enum حقيقي:** `sqlx::Type` مع `type_name = "TEXT"` يُفكّك من `shifts.status`
  (الـCHECK يحصر `open`/`closed`)، ويُسلسل `snake_case` ويُصدّر `"open" | "closed"` في TS؛
  تغيّر فحص الإغلاق إلى `ShiftStatus::Closed` بدل مقارنة نصية. اختبار وحدة `shift_status_reads_as_text`
  يحرس نوع العمود.
- **لا تغيير سلوك على الشبكة:** المال يبقى نصاً منسّقاً بمنزلتين (`f2`)؛ `payments_by_method` صار
  `BTreeMap<String, String>` (مفاتيح مرتّبة كما كان `ORDER BY pm.code`) و`to_json` استُبدل بـ`to_dto`.
- **`ts-rs` feature `chrono-impl`:** `opened_at`/`closed_at` تُصدَّر `string` (‏Cargo.lock: سطر واحد).
  `shift_number`/`orders_count`/`invoices_count` لها `#[ts(type = "number")]` كي لا يخرج `bigint`.
- **`packages/types/src/index.ts`:** حُذفت `Shift` و`ShiftTotals` اليدويتان وأُعيد تصدير المُولّد
  (الآن 20 توليداً)؛ `ShiftsScreen`/`ShiftPanels` يستعملان `Paged<ShiftSummary>` للسجل.
- **التحقق:** توليد 20/20 · `typecheck` · `build` · `lint` · `vitest 14/14` · وحدة 53 · تكامل 25 ·
  خصائص 6 · ترقية 1 · `fmt` · `clippy -D warnings` · `machete` · `check:types`.

### 2026-12-06 — توليد شريحة tables من Rust (`TableStatus` · `TableRow` · `TableSection`)

- **`TableStatus` enum حقيقي في `server/src/catalog/dto.rs`:** `sqlx::Type` مع `type_name = "TEXT"`
  فتُفكَّك من عمود `dining_tables.status` مباشرة (الـCHECK في المخطط يحصر القيم الأربع)؛ يُسلسل
  `snake_case` ويُصدّر اتحاداً في TS. `occupied` يبقى مدفوعاً من الطلبات فقط.
- **`TableRow` و`TableSection`** في `dto.rs` (بـ`sqlx::FromRow`)؛ `list_tables` و`list_sections`
  يقرآن إليهما مباشرة بدل `json!` من صفوف tuple — نفس الحقول ونفس الترتيب.
- **اختبار وحدة حارس:** `table_status_reads_as_text` يثبت أن `TypeInfo` للـenum = `TEXT`؛ لو تغير
  العمود إلى نوع enum في القاعدة يفشل الاختبار بدل أن يفشل فك الترميز وقت التشغيل.
- **`packages/types/src/index.ts`:** حُذفت التعريفات اليدوية الثلاثة وأُعيد تصدير المُولّد
  (الآن 16 توليداً).
- **التحقق:** توليد 16/16 · `typecheck` · `build` · `lint` · `vitest 14/14` · `cargo test --all` ·
  `fmt` · `clippy -D warnings` · `check:types`.

### 2026-12-06 — توليد شريحة catalog من Rust (`Category` · `Product` · `Modifier` · `ProductDetail`)

- **`Category` و`Product`** في `server/src/catalog/products.rs` يحملان الآن `ts_rs::TS` ويُصدّران إلى
  `packages/types/src/generated/`؛ حقلا المال `price`/`tax_rate` لهما `#[ts(type = "string")]` /
  `"string | null"` لأن `Decimal` يُسلسل نصاً (`decimal_string`) — نفس العقد اليدوي حرفياً.
- **`server/src/catalog/dto.rs` جديد:** `Modifier` (بـ`sqlx::FromRow`) و`ProductDetail`. قائمة المعدّلات
  و`GET /products/{id}` يُنشئان بنى مُنمّطة بدل `json!` + `price.to_string()`؛ المخرجات متطابقة
  (نفس الحقول، نفس الترتيب، السعر نصاً).
- **`packages/types/src/index.ts`:** حُذفت التعريفات اليدوية الأربعة وأُعيد تصدير المُولّد.
- **البوابة:** خطوة `Generated types match the server (ts-rs)` تغطي الأنواع الجديدة (13 توليداً).
- **التحقق:** توليد 13/13 · `typecheck` · `build` · `lint` · `vitest 14/14` · `cargo test --all` ·
  `fmt` · `clippy -D warnings` · `check:types`.

### 2026-12-06 — توليد شريحة auth من Rust (`User` · `RoleRef` · `LoginResponse` · `SessionInfo`)

- **`server/src/auth/dto.rs` جديد:** البنى الأربع التي تُرسل فعلاً فيlogin/session مُعرّفة في Rust مع `ts_rs::TS`،
  وتُصدّر إلى `packages/types/src/generated/`؛ `rbac_user_profile` يعيد `User` بدل `serde_json::Value`،
  و`LoginResponse` و`SessionInfo` يُبنيان كبنى مُنمّطة بدل `json!` — نفس الحقول ونفس الترتيب ونفس القيم
  (`device_token` يُحذف عند غيابه، `is_active` يبقى غائباً في ملف الجلسة).
- **مجموعات القيم المغلقة تبقى `String` وقت التشغيل:** `locale` و`device_app_type` يُثبتان الاتحاد في TS بـ
  `#[ts(type = ...)]`، فلا يتحول قيمة غير متوقعة في القاعدة إلى فشل تسلسل — نفس سلوك اليوم.
- **`expires_in: i64` مع `#[ts(type = "number")]`:** يمنع خروج `bigint` في TS كما في `Paged`.
- **`packages/types/src/index.ts`:** حُذفت النسخ اليدوية الأربع وأُعيد تصدير المُولّد؛ `device_app_type`
  صار حقلاً مطلوباً في TS لأن الخادم يرسله دائماً (كان موسوماً اختيارياً خطأً).
- **البوابة:** خطوة `Generated types match the server (ts-rs)` نفسها تغطي الأنواع الخمسة الجديدة
  (`npm run check:types` يكتشف أي انحراف).
- **التحقق:** توليد 9/9 · `typecheck` (الخمس تطبيقات) · `build` · `lint` · `vitest 14/14` ·
  `cargo test --all` · `fmt` · `clippy -D warnings` · `cargo machete`.

### 2026-12-06 — توليد TypeScript من Rust لمغلّف الـAPI (ts-rs) + فحص انحراف في CI

- **المغلّف صار له مصدر واحد:** `response.rs` يعرّف `ApiMeta` · `ApiSuccess<T>` · `Paged<T>`، و`error.rs` يعرّف
  `ApiErrorBody` · `ApiFailure`؛ `ok`/`created` و`IntoResponse` **تُسلسل هذه البنى نفسها** بدل `json!` يدوي،
  فما يُرسل على الشبكة وما يُولَّد للواجهة من مصدر واحد.
- **`packages/types/src/generated/` من ts-rs 12:** خمس ملفات `.ts` مع رأس "do not edit"، و`index.ts`
  يعيد تصديرها بدل النسخ اليدوية (`ApiEnvelope<T>` يبقى اتحاداً مكتوباً كثلاً لأن ts-rs لا يمثل الاتحادات).
  `Paged` يحمل `#[ts(type = "number")]` على `i64` كي لا يخرج `bigint` — القيم تُسافر كأرقام JSON.
- **البوابة:** `npm run gen:types` يولّد، و`npm run check:types` يفشل عند أي انحراف، وخطوة CI مسماة
  `Generated types match the server (ts-rs)` تشغّل اختبارات التصدير ثم `git diff --exit-code` على المجلد.
- **بلا تغيير سلوك:** نفس شكل JSON حرفياً (`success` · `data` · `meta.request_id` · `error.details: []`)؛
  الفرق أن فشل تسلسل غير متوقع صار 500 صريحاً بدل `data: null` صامت — لا مسار حالي يصل إليه.
- **التحقق:** `gen:types` 5/5 · `typecheck` (الخمس تطبيقات) · `build` · `lint` · `vitest 14/14` · `fmt` ·
  `clippy -D warnings` · `cargo test --all` · `cargo machete` · `version:check` · YAML.
- **المتبقي في التوليد:** بقية الأنواع (auth · catalog · orders …) ما زالت يدوية وتُولد تدريجياً عند
  تحويل مساراتها إلى DTOs مُعرّفة في Rust.

### 2026-12-06 — بوابة خصائص المال (`proptest`): تقريب half-up · استرداد ≤ مدفوع · تقسيم/دمج

- **`server/tests/money_properties.rs` جديد (6 خصائص):** تُختبر الدوال التي تستدعيها المسارات
  الحقيقية على مبالغ عشوائية بالسنت (بلا `f64` في الاختبار ولا في الكود):
  `round2` مقابل أوراكل صحيح مستقل `(thousandths + 5) / 10` (half-up بعيداً عن الصفر، بما يشمل
  السالب)، والثبات `round2(round2(x)) = round2(x)`، والتماثل `round2(-x) = -round2(x)`،
  ومسافة لا تتجاوز نصف سنت؛ هوية الضريبة `total = net_total + tax_total` في النموذجين مع
  `net/ tax ≥ 0`؛ **استرداد لا يتجاوز المدفوع** (الرصيد غير سالب ⟺ `refund ≤ paid`، والاسترداد
  الكامل يُصفّر الرصيد)؛ **التقسيم يحفظ الوحدات والمبلغ** (فرق ≤ سنتين لكل سطرين ناتجين)؛
  و**الدمج يحفظ المال** (كل حقول الإجمالي ضمن سنت من مجموع الطلبين).
- **دوال نقية مشتركة في `money.rs` بدل حساب مكرر:** `line_total(unit, modifiers, qty)`
  (يستدعيها التقسيم وتقليص السطر المصدر في `orders/structure.rs`)، و`tax_breakdown(net, rate, inclusive)`
  (يستدعيها `orders::service::recompute_totals` بدل الفرعين المكررين)، و`outstanding(total, paid)`
  (يستدعيها حارس الدفع في `payments/service.rs`). نفس المعادلات حرفياً — لا تغيير سلوك.
- **`proptest 1.12` كتبعية تطوير فقط** (17 حزمة في `Cargo.lock`، لا تدخل ثنائي الإصدار)،
  و`npm run test:money`، وخطوة CI مسماة `Money properties` في job ‏`server`.
- **التحقق:** `cargo fmt --check` نظيف · `clippy --all-targets -D warnings` نظيف · الاختبارات
  6/6 خصائص + 30 وحدة + 25 تكامل + 1 ترقية خضراء · `cargo machete` يرى `proptest` مستخدمة.

### 2026-12-05 — بوابة اختبارات الترقية (مخطط N-1 → إقلاع → ترحيلات → صحة بيانات)

- **`server/tests/upgrade.rs`:** ينشئ قاعدة نظيفة، يطبق كل ترحيلات الإصدار السابق (كل الملفات عدا الأحدث)،
  يزرع تاريخاً واقعياً (مستخدم، منتج، طلب مكتمل مدفوع نقداً، بند، دفعة، سجل تدقيق)، يأخذ بصمة للبيانات،
  ثم **يقلع ثنائي `ros-server` نفسه** على القاعدة وينتظر `/api/v1/system/health` — أي أن الترحيلات تُطبَّق
  عبر مسار الإقلاع الحقيقي لا عبر استدعاء `Migrator` في الاختبار.
- **ما يتحقق منه بعد الإقلاع:** أحدث إصدار مخطط مسجّل؛ كل ترحيل مضمّن مسجّل مرة واحدة وبصمة `checksum`
  مطابقة (يكشف تعديل ترحيل بعد إصداره)؛ إعادة تشغيل الترحيلات لا تفعل شيئاً؛ بصمة البيانات (العدد، مجاميع
  المبالغ النصية، الدفعات، التدقيق) لم تتغير؛ الطلب ما زال `12.50` و`paid = net = total`؛ لا مفاتيح
  أجنبية يتيمة؛ `total = net_total + tax_total` سليم؛ وإعادة إرسال نفس مفتاح idempotency ما زالت تُرفض بـ`23505`.
- **محلياً وفي CI:** `npm run test:upgrade` للأمر المباشر، وخطوة مسماة `Upgrade path gate` في job ‏`server`
  (قاعدة PostgreSQL حيّة موجودة هناك أصلاً). بدون اتصال إداري بالقاعدة يطبع الاختبار سطر تخطٍّ بدل الفشل.
- **بلا تغيير سلوك:** لا ترحيل ولا كود إنتاجي جديد؛ الملف اختبار فقط.

### 2026-12-05 — cargo-machete في بوابة الاستدامة + حذف `tower` الميت

- **`cargo-machete` داخل نفس السكربت:** `scripts/check-supply-chain.sh` صار يشغّل الأداة بعد `cargo-deny`،
  ويفحص أن كل تبعية معلنة في `server/Cargo.toml` مذكورة فعلاً في `src/` أو `tests/`؛ غياب الأداة
  يخرج برسالة تركيب واضحة مثل `cargo-deny`. `npm run check:deny` يغطي الاثنين بلا أمر جديد.
- **بلا `--with-metadata`:** تلك الراية تعيد كتابة `Cargo.lock`، وبوابة للقراءة فقط لا يجب أن تعدّل الملف
  (وبقية الـCI يعمل بـ`--locked`). الإيجابيات الكاذبة تُستثنى في `[package.metadata.cargo-machete]`.
- **تبعية ميتة محذوفة:** `tower = { version = "0.5", features = ["util"] }` كان في `server/Cargo.toml`
  بلا أي استدعاء `tower::` في `src/` أو `tests/` (كل ما نحتاجه يأتي عبر `tower-http` وaxum). أُزيل،
  فتراجعت ميزة `util` غير المستخدمة من الرسم.
- **job ‏`supply-chain` في CI** يثبّت الأداة الثانية عبر `taiki-e/install-action` (`cargo-deny,cargo-machete`)
  ويشغّل نفس السكربت، فالبوابة واحدة محلياً وفي CI.

### 2026-12-05 — بوابة الاستدامة (cargo-deny) كسكربت مشترك وjob مستقل

- **سكربت واحد للبوابة:** `scripts/check-supply-chain.sh` يشغّل الفحوص الأربعة **صراحةً**
  (`advisories · bans · licenses · sources`) على `server/Cargo.lock` بالسياسة في `server/deny.toml`،
  فلا يستطيع إصدار جديد من cargo-deny أن يغيّر ما تفرضه البوابة بصمت. إن غاب `cargo-deny` يخرج برسالة
  تركيب واضحة بدل خطأ غامض.
- **`--offline` (أو `CARGO_DENY_OFFLINE=1`):** يشغّل الفحص بقاعدة RustSec المخزّنة محلياً بلا شبكة —
  مسار موثّق للأجهزة بلا إنترنت أو خلف git proxy معطّل (استُخدم في تشغيل هذه الخطوة).
- **`npm run check:deny`** من الجذر: نفس السكربت ونفس السياسة، بلا معرفة مسبقة بمجلد الخادم.
- **job مستقل `supply-chain` في CI** كان خطوتين داخل job `server`، وفُصل لأنه لا يبني شيئاً ولا يحتاج
  PostgreSQL: checkout + toolchain + `taiki-e/install-action` (ثنائي جاهز بدل `cargo install --locked`
  الذي يكلّف دقائق) ثم السكربت نفسه. صار سياقاً مستقلاً قابلاً للإدراج في branch protection،
  و`server` يبقى fmt · clippy · test فقط.
- **تشغيل أخضر:** `advisories ok, bans ok, licenses ok, sources ok` — استثنينا chrono/chrono-tz موثقان
  في `server/deny.toml` و`server/.cargo/audit.toml`، وتكرار `rand` 0.8/0.9 المثبّت بـ sqlx-postgres يبقى
  `warn` لا حاجزاً (قرار مراجعة لا فشل تلقائي).

### 2026-12-05 — تفكيك `auth/mod.rs` (815 سطراً)

`server/src/auth/mod.rs` → خمسة ملفات جديدة بجانب `service.rs` الذي لم يُمس:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `mod.rs` | 135 | إعلانات الوحدات + إعادة التصدير + `router()`/`protected_router()` + اختبارات الحدّ |
| `login.rs` | 224 | `login` · `pin_login` · `issue_pair` · `refresh` · `validated_app_type` |
| `sessions.rs` | 202 | `logout` · `session_info` · `my_sessions` · `revoke_my_session` · `change_password` |
| `rate_limit.rs` | 201 | `AuthBucket` · `RateLimits` · `admit` · `client_ip` · `auth_rate_limit_mw` · `throttle_account` |
| `profile.rs` | 52 | `rbac_user_profile` (الشكل المشترك لملف المستخدم) |
| `bodies.rs` | 48 | `LoginBody` · `PinLoginBody` · `RefreshBody` · `DeviceGate` · `ChangePasswordBody` |

- نقل ميكانيكي: لم يتغير أي استعلام أو حدّ (rate/bucket/account) أو حدث أو تدقيق. تحقّق آلي
  بمقارنة كل سطر غير فارغ: الفروق كلها هيكلية (`pub(super)` على الـhandlers، وتأهيل الـrouter
  بـ`login::`/`sessions::`، وتقسيم `use`، ومسار `AxumResult` الكامل في التواقيع)، ولم يغب أي سطر منطقي.
- السطح العام كما هو بإعادة التصدير: `auth::{router, protected_router, auth_rate_limit_mw,
  rbac_user_profile, AuthBucket, RateLimits, LoginBody, PinLoginBody, RefreshBody, DeviceGate,
  ChangePasswordBody, service}` — مواضع الاستدعاء في `lib.rs` و`rbac/{users,overrides}` و`main.rs`
  و`tests/integration.rs` لم تُمس.
- `RateLimits`/`AuthBucket`/`admit` بقيت في `rate_limit.rs` وحده: الطبقتان (IP الكلي + الحاوية
  لكل عملية) والتهدئة لكل حساب ما زالت تمر بنفس النافذة المنزلقة `admit`، فالسلوك الأمني
  (ROS-SEC-003) غير قابل للانحراف بين مسارين.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 30 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — تفكيك `printing/mod.rs` (1050 سطراً)

`server/src/printing/mod.rs` → خمسة ملفات، و`escpos.rs` لم يُمس:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `handlers.rs` | 540 | `GET/POST /print/jobs` · claim · raw · mark · reprint · cancel · retry |
| `spool.rs` | 197 | `claim`/`claim_one` بحجز `FOR UPDATE SKIP LOCKED` · `release` · `try_send` عبر TCP 9100 |
| `payloads.rs` | 180 | بناء إيصال الفاتورة وتذكرة المطبخ من SQL إلى بايتات ESC/POS |
| `enqueue.rs` | 127 | `enqueue` (مع `dedupe_key`) · `enqueue_kitchen` · `enqueue_receipt` |
| `mod.rs` | 48 | إعلانات الوحدات + إعادة التصدير + الـrouter |

- نقل ميكانيكي: لم يتغير أي استعلام أو حارس أو حدث. تحقّق آلي: كل سطر غير فارغ في الملف القديم
  موجود في الجديد؛ الفروق كلها هيكلية (`pub(super)` على الـhandlers والـDTO، ومسارات الـrouter،
  وتقسيم `use`، وتغليف توقيع `ticket_payload` على سطرين).
  والتحقق أمسك فرقًا حقيقيًا فأُعيد: سلسلة `.flatten()` بعد قراءة `station_id` في `enqueue_kitchen`
  (تذكرة بلا محطة تُبقي `None` بدل أن يفشل فكّ الترميز على `NULL`).
- السطح العام كما هو بإعادة التصدير: `printing::{enqueue, enqueue_kitchen, enqueue_receipt,
  claim, ClaimedJob, escpos, router}` — مواضع الاستدعاء في `orders::{lifecycle, items}`
  و`payments` و`reports::financial` و`lib.rs` لم تُمس.
- قاعدة «حجز واحد لكل مهمة» (ROS-PRINT-001: `pending|retrying → claimed → sending → sent|failed|retrying`)
  صارت في `spool.rs` وحده: كل من المرسل المباشر ووكلاء الشبكة يمرون بنفس `FOR UPDATE SKIP LOCKED`،
  وتحرير الحجز عند غياب الطابعة أو انتهاء المهلة لم يتغير.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 30 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — تفكيك `catalog/inventory.rs` (1090 سطراً)

`server/src/catalog/inventory.rs` → ستة ملفات في مجلد `inventory/`، بتقسيم حسب المسؤولية:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `mod.rs` | 69 | إعلانات الوحدات + `actor` المشترك + الـrouter |
| `items.rs` | 402 | إنشاء/تعديل الصنف · الجرد (`recount`) · الهدر · قائمة الأصناف |
| `warehouses.rs` | 257 | المستودعات · رصيد الصنف لكل مستودع · التحويل بين المستودعات |
| `ledger.rs` | 236 | `post_movement`/`post_movement_in` · `resolve_warehouse` · `reverse_for_order` · `consume_for_order` |
| `ingredients.rs` | 106 | روابط مكوّنات المنتج (الوصفة) |
| `movements.rs` | 88 | سجل حركات المخزون |

- نقل ميكانيكي: لم يتغير أي استعلام أو حارس أو حدث. تحقّق آلي: كل سطر غير فارغ في الملف القديم
  موجود في الجديد؛ الأسطر «المفقودة» كلها هيكلية (`async fn`/`struct` صارت `pub(super)`، وأسطر الـrouter
  صارت بمسارات الوحدات، وفواصل الأقسام أُزيلت، وأسطر `use` أُعيد تنظيمها).
- السطح العام كما هو بإعادة التصدير: `inventory::{post_movement, post_movement_in,
  default_warehouse_id, resolve_warehouse, reverse_for_order, consume_for_order}` — مواضع الاستدعاء
  في `catalog::purchasing` و`orders::lifecycle` و`payments::service` و`invoices` لم تُمس، و`lib.rs` بلا تعديل.
- ثابت الدفتر (كل حركة تكتب سطر `stock_movements` + `stock_levels` للمستودع + `current_qty` الكلي في
  نفس المعاملة) والقيد `current_qty = SUM(stock_levels.quantity)` بقي في ملف واحد `ledger.rs`.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 30 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — تفكيك `rbac/mod.rs` (1244 سطراً)

`server/src/rbac/mod.rs` → خمسة ملفات جديدة، بتقسيم حسب المسؤولية:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `mod.rs` | 57 | إعلانات الوحدات + الـrouter + `public_router` |
| `users.rs` | 619 | المستخدمون: القائمة/التفاصيل/الإنشاء/التعديل/الحذف الناعم · تعيين الأدوار · إبطال الجلسات |
| `roles.rs` | 282 | الأدوار والصلاحيات: `list/create/update/delete_role` · `list_permissions` · `assign_permissions_tx` |
| `overrides.rs` | 148 | تجاوزات الصلاحيات لكل مستخدم (`user_permissions`) |
| `audit.rs` | 121 | عارض سجل التدقيق (`system.logs`) |
| `guards.rs` | 72 | `assert_can_grant` · `assert_not_last_owner` · `validate_pin` |

- نقل ميكانيكي: لم يتغير أي استعلام أو حارس أو حدث تدقيق. تحقّق آلي: كل سطر غير فارغ في الملف القديم
  موجود في الجديد؛ الأسطر «المفقودة» الـ28 كلها هيكلية (تعديل الظهور إلى `pub(super)`، وفواصل أقسام
  أُزيلت، وأسطر `use` أُعيد تنظيمها).
- السطح العام كما هو: `rbac::router` و`rbac::public_router` و`rbac::middleware` و`rbac::app_type`
  و`rbac::devices` — 47 موضع استدعاء خارجي (`rbac::middleware::AuthContext`) لم يُمس، و`lib.rs` بلا تعديل.
- الحراس الأمنيون في مكان واحد (`guards.rs`) يستدعيهم `users` و`roles` و`overrides` بلا تكرار:
  لا مانح يمنح صلاحية لا يملكها (F-25)، ولا حساب يترك التثبيت بلا Owner نشط، وإعادة تعيين كلمة سر/PIN
  لمالك آخر محصورة بمالك آخر (F-26).

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 30 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — قائمة الطلبات لا تُستبدل باستجابة قديمة

بعد تحديد القناة في شاشة الطلبات كان الطلب الذي بدأ قبل التغيير يصل متأخرًا ويكتب فوق القائمة
المفلترة، فتعود الطلبات من كل القنوات مع بقاء الفلتر ظاهرًا. `OrdersScreen` صار يخصّص رقمًا لكل
تحميل ولا يكتب الحالة إلا لآخر طلب (`latestRequest`)، فلا تعود الفلترة تُلغى صامتة. السباق ظهر
فعليًا في e2e (صف QR فوق صف POS أثناء قراءة التفاصيل).

### 2026-12-05 — تفكيك `orders/mod.rs` (1842 سطراً)

`server/src/orders/mod.rs` → ثمانية ملفات، بتقسيم حسب المسؤولية:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `mod.rs` | 190 | `actor` · `validate_transition` · `insert_item_tx` + السطح العام + الـrouter |
| `lifecycle.rs` | 522 | الإنشاء (`CreateOrderCore`/`create_order_core`) · submit/hold · resume · complete · cancel |
| `structure.rs` | 386 | transfer · split · merge |
| `items.rs` | 259 | إضافة/تعديل/إلغاء سطر |
| `adjustments.rs` | 212 | الخصومات · الملاحظات · السجل |
| `payload.rs` | 177 | `load_order_payload` + صفوفه |
| `dto.rs` | 113 | أجسام الطلبات |
| `queries.rs` | 112 | القائمة وقراءة طلب |

- نقل ميكانيكي: لم يتغير أي استعلام أو حارس أو حدث. تحقّق آلي: كل سطر غير فارغ في الملف القديم
  موجود في الجديد (66 سطراً «مفقوداً» كلها هيكلية: `async fn` صار `pub(super) async fn`، وحقول
  الـDTO صارت `pub(super)`، وفواصل الأقسام، وسطر الـrouter الذي صار `lifecycle::create_order`).
- السطح العام محفوظ بإعادة التصدير: `orders::NewItemInput` (يستهلكه `device_channel`)،
  و`orders::{create_order_core, CreateOrderCore, load_order_payload, router}` كما كانت.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 30 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · e2e **63/63**.

### 2026-12-05 — نقل معالج التثبيت إلى `system/`

`server/src/install.rs` (309 أسطر) + `setup_page.html` → **`system/install.rs`** و`system/setup_page.html`.

- `git mv` فقط: `GET /setup` و`GET /setup/status` و`POST /setup/initialize` بنفس المسارات والحراس
  (قفل `pg_advisory_xact_lock`، وإعادة الفحص داخل المعاملة، وإغلاق المعالج نهائياً بعد أول مالك).
- `include_str!("setup_page.html")` نسبي لموضع الملف، فنُقلت الصفحة معه؛ المسار العام لم يتغير.
- `lib.rs` يعيد تصدير `system::install` فبقي `install::router()` في الموجه العام المحدود المعدل كما هو.
- بهذا اختفى كل ملف نطاق في الجذر (`ledger`, `kds`, `hr`, `shifts`, `system`, `tables`, `install`): كلها
  مجلدات بنفس النمط. بقيت الملفات الكبيرة التالية وقد كُتبت في الخطة: `orders/mod.rs` 1842 ·
  `rbac/mod.rs` 1244 · `catalog/inventory.rs` 1090 · `printing/mod.rs` 1050 · `auth/mod.rs` 815 (فُكّك).

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 30 وحدة + 25 تكامل ✓
(منها `install_wizard_creates_owner_only_once`) · lint 0/0 · typecheck 0 · e2e **63/63**.

### 2026-12-05 — نقل `tables` إلى `catalog/`

`server/src/tables.rs` (346 سطراً) → **`catalog/tables.rs`**، كما في §4.1 (الكتالوج = ما يُبيع + ما يُخزّن).

- `git mv` نقل كامل، لا تعديل في سطر واحد: المسارات (`/table-sections`، `/tables`، الحالة، السجل) والحراس
  (`orders.view`، `orders.edit`، `system.configuration`) وسجل `table_status_history` ونشر
  `tables.status.changed` كما هي.
- `lib.rs` يُبقي المسار القديم بإعادة تصدير `catalog::tables`، فلا مستهلك ولا اختبار تكامل تغيّر.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 30 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — تفكيك `system`

| قبل | بعد |
|---|---|
| `system.rs` = 410 سطراً | **`system/`** — `mod.rs` 53 (الـrouters + دورة تقليم الجلسات) |
| — | `ws.rs` 186 — قناة WebSocket: مصادقة أول إطار، القنوات حسب الصلاحيات، إعادة تحقق كل 60 ثانية، ping→pong |
| — | `metrics.rs` 165 — العدادات التشغيلية (قاعدة، أجهزة، نسخ، طباعة، دفتر، أعباء الجهاز) |
| — | `health.rs` 27 — فحص الصحة العام قبل الدخول |

- `system::open_router` و`system::protected_router` و`system::session_prune_loop` بمساراتها الأصلية؛
  لا تغيير في الحراس (`users.view` للعدادات) ولا في شكل الاستجابة ولا في دورية التقليم (6 ساعات).

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · **30 وحدة** + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — إصلاح سباق حقيقي في `orders.spec.ts`

التشغيل الكامل كشف فشلاً حقيقياً (لا عيباً في الخادم): مساعد `channel()` كان ينتظر ظهور أي
`tbody tr`، وهي مرئية قبل إعادة التحميل — فقرأ طلب QR الذي أنشأه مشروع `qr` بالتوازي وادّعى أن ما
يراه هو فلتر POS. صار ينتظر استجابة `/api/v1/orders?…source=<x>` ثم يتحقق من قيمة الفلتر نفسها.

### 2026-12-05 — بوابة sqlx offline في CI

- **job جديد `sqlx-offline`:** بلا خدمة PostgreSQL، يبني `--all-targets --locked` بـ`SQLX_OFFLINE=true`،
  أي إثبات أن الخادم يُبنى بلا قاعدة قريبة منه.
- **حارس الماكروهات:** إن ظهر `sqlx::query!` / `query_as!` / `query_scalar!` (يحتاج القاعدة وقت البناء)
  يفشل الـjob برسالة تطلب `cargo sqlx prepare --workspace` والتزام `server/.sqlx` — أو البقاء على
  الاستعلامات وقت التشغيل. المشروع اليوم بلا ماكروهات، فهذه البوابة تحمي هذا القرار من الانزلاق الصامت.
- **عيب سابق مكشوف:** سطر `name: Supply chain (cargo-deny: advisories …)` كان بلا اقتباس، و`: ` داخل
  قيمة YAML يمنع التحليل — أي أن ملف الـworkflow كله لم يكن YAML صالحاً. أُضيف الاقتباس، وتُحقّق الملف
  بـ`YAML.safe_load` وبوظائف الـjobs الستة.

**التحقق المحلي:** الحارس لا يجد ماكروهات · `SQLX_OFFLINE=true cargo build --all-targets --locked` = 0.
تشغيل الـworkflow على GitHub لم يحدث من هذا الجهاز.

### 2026-12-05 — تفكيك `config` وتقرير إعداد موحّد بالعربية

| قبل | بعد |
|---|---|
| `config.rs` = 437 سطراً، أول خطأ يوقف التحميل | **`config/`** — `sections.rs` 200 (أقسام مكتوبة الأنواع)، `mod.rs` 162، `tests.rs` 118، `validation.rs` 115، `env.rs` 48، `environment.rs` 31 |

- **أقسام مكتوبة:** `HttpSection` (الاستماع/العناوين/TLS/CORS) · `AuthSection` (التوكن/المالك/حدود المعدل) ·
  `RuntimeSection` (قاعدة البيانات/الطابعة/النسخ/السجل). كل قسم يقرأ متغيراته ويضيف مشاكله إلى قائمة
  مشتركة بدل التوقف عند أول خطأ.
- **تقرير واحد:** `Config::from_env` يجمع **كل** المضاكل ويعيد رسالة عربية واحدة مرقّمة بنقاط —
  مثال حقيقي من التشغيل: بلا TLS + `ROS_PUBLIC_URL` بـhttp + قائمة أصول فارغة → ثلاث مشاكل في تشغيل واحد.
- **`ROS_ENV` غير صالح:** يُبلّغ عنه ويُفترض `production` أثناء فحص بقية القيم (فشل مغلق، لا فتح).
- **`main`** يطبع الرسالة بـ`Display` لا `Debug`: سابقاً كان `?` يطبع `\u{651}` بدل الحرف العربي.
- **بلا تغيير في القواعد أو الحقول:** `Config` ما زال مسطحاً بنفس الأسماء، فكل مستهلكي (`auth`، `install`،
  `printing`، `system`، `lib`) و`tests/integration.rs` لم تُمس. الفرق المقصود هو شكل تقرير الفشل فقط.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · **30 وحدة** + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — تفكيك نطاق الورديات `shifts`

نقل ميكانيكي؛ المسارات الخمسة وحُرّاس `shifts.view/manage` منقولة حرفياً:

| قبل | بعد |
|---|---|
| `shifts.rs` = 616 سطراً | **`shifts/`** — `mod.rs` 37 (router فقط) |
| — | `api.rs` 334 — الجاري/القائمة/الفتح/الإغلاق + التدقيق ونشر `shifts.*` |
| — | `totals.rs` 181 — التجميع (مبيعات، ردود، نقد متوقع) |
| — | `record.rs` 89 — تحميل الوردية وحمولة JSON |

- معادلة النقد المتوقع (رصيد افتتاحي + مقبوض نقدي − ردود نقدية داخل الوردية) بلا تغيير، وكذلك
  قفل الصف لمنع فتح/إغلاق مزدوج.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 29 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — تفكيك نطاق الموظفين والعملاء `hr`

نقل ميكانيكي؛ المسارات (`/employees`، `/customers`) والحراس (`employees.view/manage`،
`customers.view/manage`) وسجلات التدقيق بلا تغيير:

| قبل | بعد |
|---|---|
| `hr.rs` = 683 سطراً | **`hr/`** — `mod.rs` 40 (router فقط) |
| — | `employees.rs` 347 — مع `ensure_linkable_user` (حساب واحد لكل موظف) |
| — | `customers.rs` 291 — مع `ensure_phone_free` (لا هاتف مكرر) |
| — | `common.rs` 37 — `audit_actor`، `require_name`، `clean_optional` |

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 29 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **63/63**.

### 2026-12-05 — e2e لبوابة العرض فقط في الدفتر

`ledger.spec.ts` (5 → **6 حالات**): الحالة السادسة تُثبت الوجه الآخر للبوابة — دور بـ`ledger.view`
وحده:

| # | الحالة |
|---|---|
| 6 | يُنشأ دور/مستخدم/جهاز إداري، وتُفتح الشاشة: العنوان وميزان المراجعة والقيود تظهر، بطاقة القيد اليدوي تعرض «عرض فقط — لا تملك صلاحية الترحيل»، زر «ترحيل القيد» غائب، و`POST /ledger/entries` بنفس الجلسة يعيد **403** |

- الكتابة ممنوعة في الواجهة **وفي الخادم**؛ الحالة تفحص الاثنين لا الأول فقط (نفس نمط بوابة
  `canRefund` في `invoices.spec.ts`).
- **تصحيح سابق مرافق:** خطة التحسين كانت تدعي أن هذه التغطية موجودة في `ledger.spec.ts`؛
  كشف الفحص أنها غائبة، فصُحّح الصف ثم أُغلقت الفجوة فعلياً بهذه الحالة.

**البوابات:** lint 0/0 · typecheck 0 · build 0 · مشروع `admin` 17/17 · e2e **63/63**.

### 2026-12-05 — تفكيك نطاق المطبخ `kds`

نقل ميكانيكي بلا تغيير سلوك أو مسار API، ثاني نطاق خادم بعد `ledger`:

| قبل | بعد |
|---|---|
| `kds.rs` = 471 سطراً | **`kds/`** — `mod.rs` 33 (ربط الـrouter + `pub use fire::fire_items`) |
| — | `status.rs` 213 — حالات التذكرة/الصنف والاسترجاع (تدقيق + `kds.ticket.updated`) |
| — | `tickets.rs` 134 — محطات + تذاكر مفتوحة بimportاتها |
| — | `fire.rs` 114 — `fire_items` مكتبة تُستدعى داخل معاملة الطلب |

- `crate::kds::fire_items` بقي كما هو، وتُستدعى من `orders` في موضعين (الإطلاق والـre-fire) بلا تغيير.
- الحراس (`kds.view` / `kds.manage`)، ونشر الـWebSocket، وسجلات التدقيق، والاستعلامات منقولة حرفياً.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 29 وحدة + 25 تكامل ✓ ·
lint 0/0 · typecheck 0 · build 0 · e2e **62/62**.

### 2026-12-05 — تفكيك نطاق الدفتر `ledger`

أول نطاق خادم بعد إعادة هيكلة `catalog/` و`reports/` و`backup/`. نقل ميكانيكي بلا تغيير سلوك
أو مسار API:

| قبل | بعد |
|---|---|
| `ledger.rs` = 1024 سطراً | **`ledger/`** — `mod.rs` 56 (ربط الـrouter + إعادة التصدير) |
| — | `posting.rs` 388 — الأقلمة: `Line`، `post_entry`، `find_entry`، `reverse_entry` + الترحيلات التلقائية |
| — | `journal.rs` 316 — القيود اليدوية والقائمة والنطاق الزمني |
| — | `coa.rs` 156 — أكواد الحسابات، `tender_account`، واجهة الحسابات |
| — | `periods.rs` 102 — قفل/فك قفل الفترة |
| — | `trial_balance.rs` 92 — ميزان المراجعة |

- السطح العام محفوظ بإعادة التصدير: `crate::ledger::post_payment` و`post_invoice` و`find_entry`
  و`reverse_entry` و`business_date_conn` تُستدعى من `payments`/`orders`/`invoices`/`purchasing`
  بنفس المسار (10 مواضع خارجية).
- حراس الصلاحيات (`ledger.view` / `ledger.post` / `ledger.close`) والاستعلامات والسطور المحاسبية
  منقولة حرفياً — الدفتر المزدوج وبصمة منع الترحيل المكرر بلا مساس.

**البوابات:** `cargo fmt --check` 0 · `clippy --all-targets -D warnings` 0 · 29 وحدة + 25 تكامل
على PostgreSQL حقيقي ✓ · lint 0/0 · typecheck 0 · build 0 · e2e **62/62**.

**تصحيح:** ادعاء سابق في خطة التحسين بأن `ledger.spec.ts` يغطي «عرض فقط» كان خاطئاً — الحالات
الخمس تغطي الترحيل والرفض والقائمة والفلترة والإقفال فقط، وبوابة `canPost=false` بلا تغطية.

### 2026-12-05 — مراجعة نقدية لتفكيك `orders/`

البوابات الأربع خضراء بعد تقليص التكرار بلا تغيير سلوك (346 → 342 سطراً):

| قبل | بعد |
|---|---|
| بادج الحالة و`STATUS_TONE` مكرران في `OrdersTable` و`OrderDetailDialog` | `OrderStatusBadge` واحد في `orders/format.tsx` |
| `changeStatus` + `changeSource` متطابقتان في الشاشة | `changeFilter(changed)` واحدة، و`OrderFilters` تستقبل `onChange` بدل مُعالجين |
| `formatMoney(String(value), …)` | `formatMoney(value, …)` — الدالة تقبل رقماً |
| `PAGE_SIZE` في `orders/format.ts` (وحدة عرض) | في الشاشة: حجم طلب، لا ثابت عرضي |

**البوابات:** lint 0/0، typecheck 0، build 0، e2e **62/62**.

### 2026-12-04 — تفكيك `OrdersScreen`

| قبل | بعد |
|---|---|
| `OrdersScreen.tsx` = 198 سطراً (فلاتر + جدول + مزامنة + تفاصيل) | **109** — الحالة والجلد (`load`/`openOrder`/`changeStatus`/`changeSource`) |
| — | `orders/OrdersTable.tsx` (104) — الجدول والتنقل بين الصفحات |
| — | `orders/OrderDetailDialog.tsx` (66) — التفاصيل للقراءة فقط |
| — | `orders/OrderFilters.tsx` (51) — فلترا الحالة والقناة |
| — | `orders/format.ts` (16) — `STATUS_TONE`، `STATUSES`، `SOURCES`، `PAGE_SIZE` |

- **إمكانية الوصول:** فلتر الحالة لم يكن له اسم (فلتر القناة وحده كان له
  `aria-label`)، فأضيف `aria-label={t('app.status')}` والاختبار يعنون الفلترين
  بالاسم (`getByLabel('الحالة')` / `'القناة'`) بدل `select` الأول.
- `changeStatus`/`changeSource` جمعتا «غيّر الفلتر وأعد للصفحة 1» بدل تكرارها
  مرتين داخل JSX، و`pages` محسوبة في موضع الاستخدام.
- `lang` أُزيل من تبعيات `load`: لم يكن يُستخدم في الطلب إطلاقاً، وتنسيق
  التواريخ والأموال يحدث في العرض.

**اكتشاف من التشغيل الكامل:** الحالة الأولى في `orders.spec.ts` كانت تفترض
أن أول صف هو طلب POS، لكن مشروع `qr` يُنشئ طلباً أحدث يُظهره أولاً، فسقطت في
التشغيل الشامل ونجحت وحدها. صار الاختبار يُضيِّق على قناة POS أولاً قبل القراءة
(الالتزام نفسه).

**البوابات:** lint 0/0، typecheck 0، build 0، e2e **62/62**.

### 2026-12-04 — e2e للطلبات

`orders.spec.ts` (جديد، مشروع `orders`) — لم تكن هناك أي تغطية لشاشة الطلبات:

| # | الحالة |
|---|---|
| 1 | طلب POS المدفوع يظهر بادلته «مكتمل»، نوعه، قناته «نقطة البيع» واجماليه 40.00، ويُقرأ رقمه |
| 2 | فلتر الحالة «معلّق» يُفرغ الجدول، و«الكل» يُعيده |
| 3 | فلتر القناة «قائمة QR» يُفرغه، و«نقطة البيع» يُعيد الصف |
| 4 | صف يفتح التفاصيل: العنوان برقم الطلب، «مكتمل»، البند «برجر»، ثم المجموع الفرعي/الضريبة/المدفوع/المتبقي |

- **ترتيب المشروع مهم:** إلغاء الفاتورة في مشروع `invoices` يعيد فتح الطلب
  (يُغيّر حالته عن `completed`)، فمشروع `orders` يعمل قبل `invoices` مع تعليق
  يشرح ذلك في `playwright.config.ts`.
- فلتر الحالة بلا `aria-label` في الشاشة الحالية، فالتحقق مؤقتاً على `select`
  الأول — يُضاف الاسم أثناء التفكيك.

### 2026-12-04 — تفكيك `CustomersScreen`

| قبل | بعد |
|---|---|
| `CustomersScreen.tsx` = 242 سطراً | **141** — الحالة والكتابات (`load`/`openCreate`/`openEdit`/`save`/`remove`) |
| — | `customers/CustomersTable.tsx` (92) |
| — | `customers/CustomerDialog.tsx` (66) |
| — | `customers/format.ts` (19) — `CustomerForm`، `EMPTY_FORM`، `formFor` |

- `formFor` أزالت 4 إسنادات يدوية في `openEdit`، و`onChange(patch)` بدل
  `setForm({ ...form, x })` أربع مرات.
- **إمكانية الوصول:** زرّا الصف كانا أيقونيين بلا اسم؛ صار لكل واحد
  `aria-label="<الفعل> <اسم العميل>"` مع إبقاء `title`، والاختبار يعنونهما
  بالدور `/تعديل عميل/` و`/حذف/` بدل `getByTitle`.
- `fail(e)` واحدة بدل تكرار التوست في `save` و`remove`.
- لا تغيير على `App.tsx` ولا في الترويسات.

**البوابات:** lint 0/0، typecheck 0، build 0، e2e **58/58**.

### 2026-12-04 — e2e للعملاء + تغطية بوّابة `canRefund`

**`customers.spec.ts` (جديد، مشروع `customers`) — كانت الشاشة بلا أي تغطية:**

| # | الحالة |
|---|---|
| 1 | الحالة الفارغة «لا يوجد عملاء بعد» + سطر نطاق «برامج الولاء خارج النطاق» |
| 2 | إنشاء بكل الحقول → الاسم والهاتف والبريد والملاحظات و«نشط» في الصف |
| 3 | التعديل: النموذج يفتح مُعبَّأً، والحفظ يبقى بعد `reload` والهاتف القديم يختفي |
| 4 | الحذف: تأكيد الأرشفة بنصّه، ثم عودة الجدول فارغاً |

**`invoices.spec.ts` — حالة جديدة لبوّابة `canRefund`:**
تنشئ دوراً بصلاحية واحدة (`payments.view`) ومستخدماً به، وتفوّض له جهازاً وتسجّل
الدخول بجلسته، ثم تثبت أن السجل **يُقرأ** (صفوف ظاهرة) بينما زر «إلغاء الفاتورة»
**غائب** عن كل صف، وأن `POST /invoices/:id/cancel` يرجع **403** بنفس الجلسة.
هذا يسدّ النقص الموثّق سابقاً (كان `roles.spec` يغطي الـAPI فقط لجلسة الكاشير).

### 2026-12-04 — تفكيك `InvoicesScreen`

| قبل | بعد |
|---|---|
| `InvoicesScreen.tsx` = 246 سطراً (سجل + تفاصيل + حوار إلغاء) | **113** — الحالة والكتابات (`load`/`openDetail`/`closeCancel`/`cancelInvoice`) |
| — | `invoices/InvoiceTable.tsx` (76) — السجل وأزرار الإلغاء |
| — | `invoices/InvoiceDetail.tsx` (85) — بطاقة المستند: البنود والتفصيل المالي وبيانات الإلغاء |
| — | `invoices/CancelInvoiceDialog.tsx` (47) — الإلغاء بالسبب المكتوب |
| — | `invoices/format.tsx` (18) — `money` و`InvoiceStatusBadge` |

- `fmt` في التفاصيل تجمع `money(..., detail.currency, i18n.language)` ثماني مرات
  في استدعاء واحد — العملة تخص المستند لا السطر.
- `InvoiceStatusBadge` كانت دالة داخل الشاشة تُستخدم في السجل والتفاصيل معاً؛
  صارت مكوّناً مشتركاً بدل تمرير دالة عبر الطبقات.
- `closeCancel` واحدة تمسح الهدف والسبب (كانتا مكرّرتين في زر الإلغاء وفي
  حوار الإغلاق).
- **أثر جانبي التقطه التشغيل الكامل:** إلغاء الفاتورة في الاختبار أزالها من
  المبيعات المدفوعة، فسقط مشروع `reportscenter` الذي يتحقق من 40.00. نُقل
  مشروع `invoices` في `playwright.config.ts` ليعمل بعد `reportscenter` مع
  تعليق يشرح السبب (التزام `c8a803b`).

**البوابات:** lint 0/0، typecheck 0، build 0، e2e **53/53**.

### 2026-12-04 — توسيع e2e للفواتير

`invoices.spec.ts` كان حالة واحدة تفتح التفاصيل ولا تغلقها، بينما **سير الإلغاء**
— الإجراء الوحيد الذي لا رجعة فيه في الشاشة — بلا أي تغطية. صار **4 حالات**:

| # | الحالة |
|---|---|
| 1 | السجل يعرض `INV-` ويفتح التفاصيل: ترويسات البنود + المجموع الفرعي + الضريبة |
| 2 | زر «إغلاق» يخفي البطاقة ولا يمسّ السجل |
| 3 | الإلغاء: زر الصف يفتح حواراً يحمل «لا يمكن التراجع»، **زر التثبيت معطّل بلا سبب**، ثم يُمكَّن ويُلغى → توست + شارة «ملغاة» + اختفاء زر الإلغاء من الصف |
| 4 | تفاصيل الملغاة تعرض «ألغاها» والسبب المكتوب |

- رقم الفاتورة يُقرأ من الصف ويُحفظ بين الحالات، فالحالات الأربع تعمل على نفس المستند.
- للصف الملغى نسختان من شارة «ملغاة» (الصف تحت الغطاء + البطاقة)، فالتحقق
  مُقيَّد بالأولى.
- **ما بقي غير مغطى:** بوّابة `canRefund` في الواجهة (زر الإلغاء يختفي لمستخدم
  بلا `orders.refund`)؛ يغطيها `roles.spec` على مستوى الـAPI (403) فقط.

### 2026-12-04 — مراجعة ناقدة لتفكيك `DevicesScreen`

| قبل | بعد |
|---|---|
| `devices/DeviceDialogs.tsx` = 175 | **130** |
| `DevicesScreen.tsx` = 192 | 197 |
| الإجمالي | **473 → 433** |

- **المرشح الوحيد الذي لم يصمد:** `RotateTokenDialog` و`DeleteDeviceDialog` كانتا
  مُغلّفَين لا يفعلان شيئاً سوى تمرير 3 props إلى `ConfirmDialog` (40 سطراً
  لحذف 22). عاد التأكيدان إلى الشاشة حيث يعيش `rotate`/`remove` ورسالة
  `deleteNote` التي تحتاج الاسم — وهو النمط الذي تتبعه بقية الشاشات.
- **ما لا يُقلَّص دون خسارة:** `DeviceList` تكرر شكل الزر الثلاثي (`aria-label`
  + `title` + المحتوى) ثلاث مرات، لكن خريطة أزرار عامة تُفقد أسماءها الصريحة
  وترتيبها الدلالي؛ أبقيتها صريحة. `role="group"` على الصف ليس زينة: هو
  مقبض الاختبار وقارئ الشاشة معاً.
- لا تغيير في السلوك أو النصوص أو الالتزامات الشبكية؛ `devices.spec.ts` 5/5 كما هو.

### 2026-12-04 — تفكيك `DevicesScreen`

| قبل | بعد |
|---|---|
| `DevicesScreen.tsx` = 258 سطراً (القائمة + 5 حوارات) | **192** — الحالة والكتابات (`register`/`authorize`/`revoke`/`startRename`/`rename`/`rotate`/`remove`) |
| — | `devices/DeviceList.tsx` (91) — الصفوف وأزرار دورة الحياة |
| — | `devices/DeviceDialogs.tsx` (175) — تسجيل، رمز لمرة واحدة، إعادة تسمية، تأكيدا التدوير والحذف |
| — | `devices/format.ts` (15) — `APP_TYPES`، `AppType`، `DeviceCredentials`، `statusTone` |

- **صف قابل للعنونة:** كل جهاز صار `role="group" aria-label={d.name}` بدل `div` مجهول،
  والاختبار يعنونه بالدور والاسم (`getByRole('group', { name, exact })`) بدل
  `locator('.ros-row--spread', { hasText })` — الذي كان قد يطابق أي صف يحتوي النص.
- `statusTone` أزالت تعبير الـternary المتداخل من `tone`، و`APP_TYPES` حُوِّل
  إلى `AppType` واحد بدل `(typeof APP_TYPES)[number]` ثلاث مرات.
- `fail(e)` واحدة بدل 7 تكرارات، و`startRename` استرجعت الإعداد المزدوج
  من داخل JSX.
- ملاحظة أمان باقية كما هي: `rotate-token` يُظهر رمزاً جديداً في نفس حوار
  "مرة واحدة"، و`delete` على جهاز الجلسة الحالية يرجع 409 ويُعرض كتوست.

**البوابات:** lint 0/0، typecheck 0، build 0، e2e **50/50**.

### 2026-12-04 — توسيع e2e للأجهزة

`devices.spec.ts` كان حالة واحدة (تفويض/إلغاء) في 44 سطراً. صار **5 حالات**
serial تغطي كل كتابات الشاشة:

| # | الحالة |
|---|---|
| 1 | تسجيل جهاز من الحوار + عرض الرمز مرة واحدة (توكن > 20 حرفاً، و`device_id` غير فارغ) ثم ظهوره `pending` |
| 2 | تفويض → `authorized`، إلغاء تفويض → `revoked` |
| 3 | إعادة تسمية: النموذج يفتح بالاسم الحالي، والحفظ يبقى بعد إعادة تحميل الصفحة |
| 4 | تدوير التوكن: تأكيد يشرح الأثر، ثم توكن جديد **مختلف** عن الأول |
| 5 | حذف: نص التأكيد يحمل اسم الجهاز، ثم يختفي الصف |

- **حواران بنفس العنوان:** حوار الإنشاء وحوار الرمز يحملان عنوان
  `devices.registered` نفسه، فـ`getByRole('dialog')` غير حصري. الحوار المعني
  يُحدد بحقل `device_token` الذي لا يوجد في غيره.
- زر الإنشاء نصه `app.create` = «إضافة» وليس «إنشاء».

### 2026-12-04 — تفكيك `ShiftsScreen`

| قبل | بعد |
|---|---|
| `ShiftsScreen.tsx` = 267 سطراً (ثلاث بطاقات + جدول + حوار) | **134** — الحالة والكتابات والتركيب |
| — | `shifts/ShiftPanels.tsx` (171) — `CurrentShiftCard`، `OpenShiftCard`، `ShiftHistoryCard` + `Row` محلية |
| — | `shifts/CloseShiftDialog.tsx` (59) — النقد المعدود والملاحظات |
| — | `shifts/format.ts` (9) — `amount` |

- مكوّن `Row` لم يُمرَّر عبر الطبقات: بقي داخل ملف البطاقات حيث يُستخدم وحده.
- `amount` صارت مشتركة بين البطاقات والسجل والحوار بدل تعريفها في الملف الواحد.
- `fail(e)` واحدة بدل تكرار التوست في `openShift` و`closeShift`.
- ملكية الحالة لم تتغير: الشاشة ما زالت تملك `current`/`history`/`openingFloat`/`countedCash`/`closingNotes`/`busy`، والمجلد عرضي بـprops فقط.

**البوابات:** lint 0/0، typecheck 0، build 0، e2e **46/46**.

### 2026-12-04 — توسيع e2e للورديات

`shifts.spec.ts` كان حالتين فقط وبسقف تحقق منخفض (`getByText('100.00').first()`
يطابق أي موضع). صار **4 حالات**، مقترنة بـserial ومسندة للصف نفسه:

| # | الحالة |
|---|---|
| 1 | لا وردية مفتوحة + السجل فارغ + سطر قرار D-14/D-15 |
| 2 | فتح برصيد 100.00 → بطاقة «الوردية الحالية» بأرقامها، «مجاميع الوردية»، وصف السجل «مفتوحة» |
| 3 | إقفال بـ96.50 مقابل متوقع 100.00 → توست الإقفال، اختفاء زر الإقفال والبطاقة، والصف يحمل `96.50` و`-3.50` |
| 4 | وردية ثانية بالرصيد الافتراضي 0 وإقفال مطابق → `0.00` في الفرق |

- **إصلاح محدد:** رقم الوردية في السجل خلية عارية (`1`) وليس `وردية #1` —
  البادئة في ترويسة العمود فقط. لذا الصف يُوجد بخلية الرقم المضبوطة
  (`filter({ has: cell name '1' exact })`) لا بالنص الكامل.
- ملاحظة سلوكية للتفكيك: أثناء الوردية المفتوحة تُعرض `expected_cash` كـ`—`
  في السجل (تُحسب عند الإقفال)، بينما البطاقة تعرض `cash_expected` حياً.

### 2026-12-04 — تفكيك `EmployeesScreen`

| قبل | بعد |
|---|---|
| `EmployeesScreen.tsx` = 318 سطراً في ملف واحد | **178** — الحالة والكتابات (`load`، `save`، `toggleActive`، `remove`، حوار الحذف) والتركيب فقط |
| — | `employees/EmployeesTable.tsx` (110) — الجدول والفارغ |
| — | `employees/EmployeeDialog.tsx` (89) — نموذج الإنشاء/التعديل |
| — | `employees/format.ts` (36) — `EmployeeForm`، `EMPTY_FORM`، `formFor`، `UserOption` |

- `formFor` أزالت 7 أسطر من تعبئة النموذج المكرّرة يدوياً في `openEdit`،
  والـ`EMPTY` صار `EMPTY_FORM` في `format.ts` مثل شاشة Users.
- **إمكانية الوصول:** أزرار الصف الثلاثة أيقونية بلا نص، فأضيف لكل واحد
  `aria-label="<الفعل> <اسم الموظف>"` مع الإبقاء على `title`. الاختبار الآن
  يصل إليها بالدور والاسم (`getByRole('button', { name: /تعديل موظف/ })`)
  بدل `getByTitle` — أي يختبرها كما يراها قارئ الشاشة.
- `fail(e)` واحدة تثلّث التوست في ثلاثة مسارات (كانت تلاث مرات).
- لا سطر جديد في `App.tsx`: الشاشة تحتفظ بنفس التوقيع `{ canManageUsers }`.

**البوابات:** lint 0/0، typecheck 0، build 0، e2e **44/44** (employees 5/5 وحده).

### 2026-12-04 — e2e لشاشة الموظفين + `serial` صريح في `roles.spec.ts`

**`employees.spec.ts` (جديد، مشروع `employees`) — كان الموظفون بلا أي تغطية:**

| # | الحالة |
|---|---|
| 1 | الشاشة تفتح على الحالة الفارغة («لا يوجد موظفون بعد») وتُعلن حدودها (الرواتب خارج النطاق) |
| 2 | إنشاء موظف كامل الحقول **وربطه بحساب دخول** — الصف يعرض المسمى والهاتف واسم الحساب و«نشط» |
| 3 | التعديل يفتح النموذج مُعبَّأً من السجل، والحفظ يحدّث الصف (ويختفي المسمى القديم) |
| 4 | الإيقاف ثم التفعيل من الصف («غير نشط» ↔ «نشط») |
| 5 | الحذف يطلب تأكيد الأرشفة بنصِّه، ثم يعود الجدول فارغاً |

- أزرار الصف أيقونية بـ`title` فقط، فالاختبار يصل إليها بـ`getByTitle` — وهذا
  في حدّ ذاته دليل على نقص الـ`aria-label` فيها (مرشّح لتحسين أثناء التفكيك).
- مشروع `employees` يعتمد `seed` ويحذف سجله في نهايته، فما بعده لا يتأثر.

**`roles.spec.ts`:** `test.describe.configure({ mode: 'serial' })` مع تعليق
يشرح الاعتماد — الحالة الأولى تُنشئ الكاشير، والحالات 4-6 تعمل عليه، والأخيرة
تسجل الدخول به. الآن الاعتماد مُعلن لا حادثي، والفشل المبكر يُوقف الباقي بدل
أن يُخفيه. (44 حالة في المجموع، 39 → 44.)

### 2026-12-04 — تفكيك `UsersScreen` (357 → 229 + `users/`)

الشاشة تحتفظ بالحالة والكتابات (`load`، `submit`، `openOverrides`،
`saveOverrides`، `toggleActive`، `revokeSessions`، `remove`):

| الملف | الأسطر | يغطيه |
|---|---|---|
| `UsersScreen.tsx` | 229 | الحالة + الطلبات + التركيب + `ConfirmDialog` |
| `users/format.ts` | 32 | `isActive`، `roleNames`، `UserForm`، `EMPTY_FORM`، `formFor` |
| `users/UsersTable.tsx` | 90 | الجدول وأزرار الصف |
| `users/UserDialogs.tsx` | 170 | حوار النموذج + حوار التجاوزات الثلاثي |

- `user_is_active` كانت **بعد** استخدامها في `toggleActive` (رفع دالة) وصارت
  `isActive` في `format.ts`؛ نفس المنطق `is_active !== false` في مكان واحد.
- `formFor(u)` يُلغي تكرار بناء `{username, full_name, password:'', pin:'', role_ids}`
  الذي كان مكتوباً مرتين (إنشاء + تعديل).
- تجميع الصلاحيات حسب الوحدة (`byModule`) خرج من JSX إلى أول الحوار.
- تحسين واحد مقصود: زر التجاوزات (🔐) صار له `aria-label` من `overrides.title`
  واختبار e2e يختبره بالاسم المقروء لا بالرمز.
- حجم الشاشة 357 → **229**، والمجلد الجديد 3 ملفات؛ الإجمالي 357 → 521.
- التحقق: `lint` 0/0 · `typecheck` · `build` · **e2e 39/39**.

### 2026-12-04 — e2e لشاشة المستخدمين قبل تفكيكها

`roles.spec.ts` كان يغطي إنشاء مستخدم فقط. أُضيفت خمس حالات (13 حالة في
مشروع `roles`):

| # | الحالة | ما تحميه عند التفكيك |
|---|---|---|
| 4 | التعديل يعيد تسمية المستخدم ويُبقي دوره، واسم الدخول **معطّل** | حوار النموذج: التهيئة من الصف + شرط تعطيل الهوية |
| 5 | الإيقاف ثم التفعيل من صف الجدول (✕ ↔ ✓) | زر تفعيل/إيقاف + شرط `is_active !== false` |
| 6 | إنهاء الجلسات يُظهر توست النجاح | `revoke-sessions` + `useToast` |
| 7 | حذف مستخدم مؤقت يطلب تأكيداً بالاسم ثم يختفي | `ConfirmDialog` + `remove` |
| 8 | تجاوزات الصلاحيات تُحفظ وتُقرأ من الخادم بعد إعادة الفتح | حوار التجاوزات الثلاثي + `PUT`/`GET` overrides |

- مستخدم `e2e-temp` و`e2e-override` يُنشآن عبر الـAPI كي لا يُمسّ حساب
  الكاشير الذي يعتمد عليه اختبار الصلاحيات في نهاية الملف.
- التحقق: `e2e --project=roles` 13/13.

### 2026-12-04 — مراجعة ناقدة لتفكيك `LedgerScreen` (6 ملفات → 4)

| ما كان | ما صار | السبب |
|---|---|---|
| `TrialBalanceCard` + `JournalCard` في ملفين | `ledger/LedgerTables.tsx` (109) | جدولان للقراءة فقط في نفس الشاشة ونفس المصدر — نفس مبدأ دمج بطاقتي الكتالوج |
| `ManualEntryCard` + `PeriodsCard` في ملفين | `ledger/LedgerForms.tsx` (153) | بطاقتا كتابة متجاورتان؛ فصلُهما ملفين كان يحتاج فتح ملفين لكل تعديل عليهما معاً |
| `memo/debitCode/creditCode/amount` أربع حالات + 4 setters + 10 props | حالة `entry` واحدة + `patchEntry` + 6 props | السetters الأربعة كانت تمريراً محضاً؛ الآن `EMPTY_ENTRY` يوحّد التهيئة والتصفير |
| `e instanceof ApiClientError ? e.message : t('errors.network')` في 4 مواضع | `err(e)` واحدة | كان الثمن 4× نفس السطر داخل ملف واحد |

- حجم الشاشة 190 → **181**، والمجلد 6 → **4** ملفات، والإجمالي 480 → **469**.
- **مراجعة العين الناقدة: لا شيء آخر يستحق الحذف.** `format.ts` باقٍ لأنه
  يخدم ملفين (وإلا انتقلت `accountName` إلى المكوّن بلا مكسب)؛ شريط المدى
  باقٍ في الشاشة لأنه 3 حقول مربوطة بالحالة؛ `SOURCE_KEY` باقٍ كخريطة صريحة
  لأن استنتاجه من `source_type` سيُخفي حالات جديدة بصمت.
- التحقق: `lint` 0/0 · `typecheck` · `build` · `e2e --project=admin` 14/14.

### 2026-12-04 — تفكيك `LedgerScreen` (360 → 190 + `ledger/`)

الشاشة تحتفظ بالحالة والكتابات (`load`، `postEntry`، `lockPeriod`،
`unlockPeriod`)؛ مجلد `ledger/` عرضي بـprops فقط:

| الملف | الأسطر | يغطيه |
|---|---|---|
| `LedgerScreen.tsx` | 190 | الحالة + الطلبات + شريط المدى الزمني + التركيب |
| `ledger/format.ts` | 26 | `localIso` و`CURRENT_MONTH` و`SOURCE_KEY` و`accountName` |
| `ledger/TrialBalanceCard.tsx` | 49 | صفوف الميزان وصف الإجمالي |
| `ledger/JournalCard.tsx` | 63 | القيود وسطورها وشارة المصدر |
| `ledger/ManualEntryCard.tsx` | 84 | نموذج القيد + حالة «عرض فقط» |
| `ledger/PeriodsCard.tsx` | 68 | نموذج الإقفال وقائمة الفترات |

- `money` لم يبق دالة في الشاشة: كل بطاقة تبنيها من `currency` (أو الخاص بها)
  و`i18n.language` — `formatMoney` خرج من `LedgerScreen` بالكامل.
- `SOURCE_KEY` كان داخل المكوّن (يُعاد إنشاؤه كل render) وصار ثابتاً في الوحدة.
- شريط المدى الزمني أُبقي في الشاشة عن قصد: ثلاثة حقول مربوطة بالحالة
  مباشرة، وبطاقة له ستكون تمريراً بلا فائدة.
- الأسطر 360 → 480 (+120): الغلاف والاستيرادات والـprops، كما في تفكيك POS.
  المكسب التقسيم والاختبار، لا العدّ.
- التحقق: `lint` 0/0 · `typecheck` · `build` · **e2e 34/34** (بما فيها الحالات
  الخمس لدفتر الأستاذ المكتوبة في الالتزام السابق).

### 2026-12-04 — تغطية e2e قبل التفكيك: دفتر الأستاذ + حفظ مكونات المنتج

**`ledger.spec.ts` — من 2 إلى 5 حالات (كان يغطي الترحيل والرفض فقط):**

| # | الحالة الجديدة | ما تحميه عند تفكيك الشاشة |
|---|---|---|
| 3 | صف القيد يعرض الطرفين `1000`/`3000` والمدين/الدائن وشارة `يدوي` | جدول القيود + خرائط `SOURCE_KEY` |
| 4 | مدى بلا قيود يُفرغ اليومية ويُبقي ميزان المراجعة متوازناً | فلاتر `from/to` + `EmptyState` |
| 5 | فترة `2019-01` تُقفل (مع `أقفلها`) ثم تُفتح وتختفي | حوار/بطاقة الفترات + مساري lock/unlock |

- فتح الفترة بعد إقفالها في نفس الحالة يُعيد الحالة إلى ما كانت عليه، وفترة
  **ماضية** مُختارة قصداً كي لا تمنع قيود الشهر الحالي التي تنشئها مشاريع POS.
- الملف صار `serial`: الحالتان 3 و4 تقرآن القيد الذي ترحّله الحالة 1.

**`catalog.spec.ts` — حفظ روابط المكونات فعلياً (حالة 6 جديدة):**

- تُنشئ/تعيد استخدام صنف مخزون (عبر الـAPI بالتوكن الجالس في `localStorage`،
  كما يفعل `seed.setup.ts`)، تربطه بالمنتج بكمية `0.25`، تحفظ، **ثم تعيد فتح
  الحوار وتتحقق أن القيمة عادت من الخادم** لا من حالة محلية.
- هذا هو المسار الذي كان مذكوراً في التقرير السابق كنقص: `PUT
  /products/:id/ingredients` صار مُختبَرًا من طرف إلى طرف.

- التحقق: `lint` 0/0 · `typecheck` · `build` · **e2e 34/34** (كانت 30).

### 2026-12-04 — اختبار e2e لشاشة المنتجات + تقليص تفكيك `CatalogScreen`

**الاختبار (6 حالات جديدة في `e2e/specs/catalog.spec.ts`، مشروع `catalog`):**

| # | الحالة |
|---|---|
| 1 | الجدول يعرض المنتج المزروع 'BRG · برجر' وتصنيفه 'أطباق'، وشرائح الأصناف تحته |
| 2 | إنشاء تصنيف من بطاقته ثم ظهور الشريحة |
| 3 | إنشاء منتج: زر الإنشاء معطّل قبل اكتمال الحقول، ثم يظهر صف بتصنيفه وسعره |
| 4 | تبديل التفعيل يقلب الشارة مفعل ⇄ معطل |
| 5 | حوارا المكونات والإضافات يفتحان بالعنوان والحقول الصحيحة |
| 6 | الحذف يطلب تأكيداً يذكر اسم المنتج ثم يزيل الصف |

- المشروع `catalog` يعتمد `seed` ويحذف منتجه في آخره، فلا يغيّر ما تراه
  مشاريع POS/التقارير بعده. المجموع صار **30/30** بعد 24.
- الحالة 3 تُثبت إصلاح التفكيك: الحوار المعطوب كان سيُفشلها.

**التقليص (بلا تغيير سلوكي):**

| قبل | بعد |
|---|---|
| 7 ملفات في `screens/catalog/` | **4 ملفات** |
| `types.ts` (10 أسطر: `Shell` + `ProductDraft` + `IngLink`) | حُذف: كل نوع في الملف الذي يستخدمه |
| `ProductsCard.tsx` (105) + `CategoriesCard.tsx` (35) | `CatalogCards.tsx` (136): البطاقتان في وحدة واحدة |
| `CatalogScreen.tsx` 272 | **260**: ترتيب البطاقتين بمصفوفة بدل فرعين متطابقين |

- نفس DOM ونفس الترتيب في كل عرض (`items` / `categories` / `add`)، ونفس
  الحقول وشروط التعطيل ونفس `window.confirm` قبل الحذف.
- التحقق: `lint` 0/0 · `typecheck` · `build` · **e2e 30/30** — وهذه المرة
  الشاشة نفسها مُشغَّلة في متصفح حقيقي، لا مُصرَّفة فقط.

### 2026-12-04 — M1-ب: تفكيك `CatalogScreen.tsx` (433 سطراً)

| الملف | الأسطر | المحتوى |
|---|---|---|
| `CatalogScreen.tsx` | 272 | الحالة + كل الكتابات (`load`/`guard`/إنشاء/تعديل/حذف) + ترتيب البطاقات والحوارات |
| `catalog/ProductsCard.tsx` | 105 | جدول المنتجات وأزرار الصف |
| `catalog/ModifiersDialog.tsx` | 98 | قائمة الإضافات + إنشاء إضافة + الحفظ |
| `catalog/ProductDialogs.tsx` | 94 | حوارا إنشاء الصنف والمنتج |
| `catalog/IngredientsDialog.tsx` | 78 | محرّر روابط المكونات |
| `catalog/CategoriesCard.tsx` | 35 | شرائح الأصناف |
| `catalog/types.ts` | 10 | `Shell` · `ProductDraft` · `EMPTY_DRAFT` · `IngLink` |

- الشاشة تحتفظ بالحالة والكتابة (fetch/POST/PATCH/DELETE) والحوارات تُمرَّر لها
  بـprops مُنوَّعة فقط — نفس نمط تفكيكات M1-ب السابقة.
- بلا تغيير سلوكي: نفس الحقول والتحقق (`disabled` لكل حوار كما كان)، ونفس
  `window.confirm` قبل الحذف، ونفس ترتيب البطاقات حسب `initialView`.
- التحقق: `lint` 0/0 · `typecheck` · `build` · **e2e 24/24**. ⚠️ لا يوجد أي اختبار
  e2e يفتح شاشة المنتجات فعلياً؛ الأربعة والعشرون تمرّ دون أن تلمس هذا الملف،
  فالتفكيك مُتحقَّق منه بالمُصرِّف واللينت لا بالتشغيل.

### 2026-12-04 — مراجعة ناقدة لتفكيك POS: دمج الحوارات الصغيرة وإزالة تكرار

| قبل | بعد |
|---|---|
| 15 ملفاً في `screens/order/` | **12 ملفاً** |
| `DiscountDialog` · `MergeDialog` · `NoteDialog` · `CancelDialog` (142 سطراً في 4 ملفات) | `FormDialogs.tsx` (142) + `FormDialog.tsx` (38): قوقعة واحدة |
| `SplitDialog` · `TransferDialog` يكرران `Dialog` + زر بعرض كامل | يستخدمان `FormDialog` (`wide`) |
| `isEditable` مكرّر في `OrderScreen` و`OrderActions` | دالة واحدة في `order/format.ts` |
| `parseFloat(amount \|\| '0')` ثلاث مرات في `CheckoutDialog` | `const entered` واحدة |
| `dueAmount` داخل `useMemo` لحساب طَرَفي | ثابت عادي |

- بلا تغيير سلوكي: نفس الحقول والتنبيهات وشروط التعطيل ونفس `variant` لكل زر
  (إلغاء = danger، الباقي = primary)، ونفس `wide` في التقسيم.
- **اعتراف بالحساب:** لم ينقص عدد الأسطر (1247 → 1289)؛ المكسب هو **ثلاث ملفات
  أقل** وقوقعة حوار واحدة بدل ثلاث بدائل مكررة، والتكلفة سطور تعريف props لكل حوار.
  `ModifierDialog` و`CheckoutDialog` لم يُحوَّلا إلى `FormDialog` عن قصد: احدهما
  يحتاج `marginTop` على زرّه والآخر `size="lg"`، وإضافة خاصيتين للقوقعة
  لأجلهما يجعلها أسوأ من المكوّنين الصريحين.
- التحقق: `lint` 0/0 · `typecheck` · `build` · **e2e 24/24**.

### 2026-12-04 — M1-ب: تفكيك `OrderScreen.tsx` (728 سطراً) — شاشة الـPOS الأساسية

لا يوجد ملف باسم `PosScreen.tsx`؛ شاشة الـPOS الأساسية هي `apps/pos/src/screens/OrderScreen.tsx`.
الشاشة مالك الطلب والبيانات المرجعية وكل الكتابات وحالة الحوارات (531 سطراً، بلا JSX عرضي)،
واللوحات والحوارات في `screens/order/`:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `screens/OrderScreen.tsx` | 531 | الطلب · الجلب · `run`/`guard` · كل الكتابات · حالة الحوارات · التركيب |
| `order/CartPanel.tsx` | 107 | بنود السلة + المجاميع + أزرار الكمية/الملاحظة/الإلغاء |
| `order/OrderActions.tsx` | 84 | إجراءات دورة الحياة بشرط الحالة والصلاحية |
| `order/MenuPanel.tsx` | 76 | فلاتر الفئات + البحث + شبكة الأصناف |
| `order/CheckoutDialog.tsx` | 71 | طريقة الدفع + المبلغ + حارس الدفع الزائد |
| `order/ModifierDialog.tsx` | 58 | منتقي الإضافات |
| `order/SplitDialog.tsx` | 51 | تقسيم البنود |
| `order/TransferDialog.tsx` | 47 | نقل الطاولة (يجفي الطاولات المشغولة/خارج الخدمة) |
| `order/DiscountDialog.tsx` | 45 | خصم نسبة/مبلغ ثابت |
| `order/ReceiptCard.tsx` | 40 | إيصال آخر فاتورة + الطباعة (متصفح/خادم) |
| `order/CancelDialog.tsx` | 35 | إلغاء الطلب مع سبب |
| `order/NoteDialog.tsx` | 32 | ملاحظة المطبخ |
| `order/MergeDialog.tsx` | 30 | دمج طلب |
| `order/ProductCard.tsx` | 29 | بلاطة الصنف (`React.memo`، بقيت في نطاق وحدة مستقل) |
| `order/format.ts` | 11 | `STATUS_TONE` |

- بلا تغيير سلوكي: نفس شروط التعطيل (الكشف/الإرسال/الدفع/الخصم)، ونفس `run`
  ومعالجة `STALE_VERSION`، ونفس مفتاح الـidempotency لكل نافذة دفع، ونفس كاش
  الإضافات، ونفس `addItemStable` (الـref) حتى لا يُبطل `React.memo` في الأصناف،
  ونفس اختصار `/` للبحث، ونفس إخفاء الحالة الفارغة للوحة المطبخ.
- التحقق: `lint` 0/0 · `typecheck` (كل التطبيقات) · `build` (الخمس تطبيقات) ·
  **e2e كامل 24/24** بعد التفكيك (يشمل `pos`: الكاشير يأخذ طلباً ويغلق الفاتورة).

### 2026-12-04 — مراجعة ناقدة لتفكيك KDS: إزالة تجريدَين زائدَين

بعد إعادة القراءة بعين ناقدة، كانت هناك زائدتان لا تُضيفان قيمة وتُوهم بعمومية غير موجودة:

- `LATE_AFTER_MINUTES` كان ثابتاً مُصدَّراً يُستخدم مرة واحدة؛ أُعيد إلى الشرط نفسه
  في `TicketCard` (`mins >= 12`).
- `errorText` كان مُعرَّفاً داخل المكوّن بقيمة احتياطية مُثبتة، بينما `load` تُكرر
  التعبير حرفياً — أي مصدرين للحقيقة لنفس الرسالة. صار دالة على مستوى الوحدة
  تأخذ النص الاحتياطي، ويستخدمها `load` والمعالجات الثلاثة معاً.

لم يُخفَّض حجم `TicketCard` (180 سطراً) عن عمد: معظمه أنماط حالة مرئية لكل بند
(منتظر/طبخ/منتهي) وحالات شارة التذكرة، وأي "اختصار" فيها يُخفي شرطاً بدل أن يُزيله.
التحقق: `lint` 0/0 · `typecheck` · `build` · **e2e 24/24**.

### 2026-12-04 — M1-ب: تفكيك شاشة المطبخ `apps/kds/src/main.tsx` (444 سطراً)

لا يوجد ملف باسم `KdsScreen.tsx` في المستودع؛ شاشة KDS كاملة كانت داخل `apps/kds/src/main.tsx`
مع نقطة الدخول. فُصلت الآن: `main.tsx` نقطة دخول فقط، والشاشة في `KdsApp.tsx`، والعرض في `src/kds/`.

| الملف | الأسطر | المحتوى |
|---|---|---|
| `apps/kds/src/main.tsx` | 25 | `setAppType` · اللغة · التحميل داخل ErrorBoundary/Theme/Toaster |
| `apps/kds/src/KdsApp.tsx` | 197 | الجلسة · الخادم · حلقة WebSocket · المؤقت · الكتابات · `ConfirmDialog` |
| `kds/TicketCard.tsx` | 180 | بطاقة تذكرة واحدة: البنود + الإجراءات + عداد المنتهي |
| `kds/TicketBoard.tsx` | 82 | الفلترة بالحالة/المحطة + الترتيب + الحالة الفارغة |
| `kds/KdsHeader.tsx` | 71 | الشعار · فلاتر المحطات · الساعة · الخروج |
| `kds/format.ts` | 15 | `elapsedMinutes` · `clockTime` · `LATE_AFTER_MINUTES` |

- بلا تغيير سلوكي: نفس ترتيب التذاكر (`pending → cooking → ready` ثم الأقدم أولاً)،
  ونفس شرط "متأخرة" (`مضى ≥ 12` وليست `ready`)، ونفس دورة حياة WebSocket
  (إعادة تحميل على `kds.*`/`orders.*`، وتجاهل `subscriptions` نفسه)، ونفس
  إخفاء الحالة الفارغة أثناء خطأ التحميل (`hideEmpty`)، ونفس `bumpItem`.
- التحقق: `lint` 0/0 · `typecheck` (kds + باقي التطبيقات) · `build` (الخمس تطبيقات) ·
  **e2e كامل 24/24** بعد التفكيك (يشمل `kds`: بدء التذكرة وإنهاءها من المطبخ).

### 2026-12-04 — M1-ب: تفكيك `PurchasingScreen.tsx` (357 سطراً)

الشاشة مالك الجلب والكتابة ونماذج الإدخال (259 سطراً)، والقوائم والحوارات الثلاثة في `screens/purchasing/`:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `screens/PurchasingScreen.tsx` | 259 | التبويب · `load` · إنشاء/إرسال/إلغاء/استلام · حوارات |
| `purchasing/CreatePurchaseOrderDialog.tsx` | 106 | مورّد + ملاحظة + محرر البنود (صنف/كمية/تكلفة) |
| `purchasing/ReceivePurchaseOrderDialog.tsx` | 84 | تفاصيل الأمر + كميات الاستلام (حالة `sent` فقط) |
| `purchasing/PurchaseOrderList.tsx` | 60 | أوامر الشراء + إجراءات حسب الحالة |
| `purchasing/AddSupplierDialog.tsx` | 51 | إضافة مورّد |
| `purchasing/SupplierList.tsx` | 32 | قائمة المورّدين (قراءة فقط) |
| `purchasing/format.ts` | 19 | `poNumber` · `statusTone` · نوع `BadgeTone` |
| `purchasing/types.ts` | 15 | `PoDetail` · `PoLineDraft` |

- بلا تغيير سلوكي: نفس مفاتيح i18n والنصوص والأنماط، ونفس شروط تعطيل زر الإنشاء،
  ونفس تصفية البنود بـ `parseFloat > 0` قبل الاستلام، وإعادة التحميل بعد كل كتابة كما كانت.
- التحقق: `lint` 0/0 · `typecheck` (admin) · `build` (الخمس تطبيقات) ·
  **e2e كامل 24/24** بعد التفكيك (يشمل `purchasing`: دورة أمر شراء كاملة حتى الاستلام).

### 2026-12-04 — M1-ب: تفكيك `ReportsScreen.tsx` (376 سطراً)

الشاشة مالك المدى والتقرير المختار والجلب/التصدير والتوست (109 سطراً)، وكل تقرير في بطاقة عرضية:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `screens/ReportsScreen.tsx` | 109 | الاختيار والمدى · `/reports/*` · التصدير · `money` |
| `reports/ReportPicker.tsx` | 63 | أزرار التقارير الستة + المدى + تحديث (`REPORTS`) |
| `reports/ReportView.tsx` | 29 | التوزيع حسب حقل `data.report` (المُحمَّل فعلاً، لا التبويب) |
| `reports/SalesReportCard.tsx` | 50 | المبيعات اليومية/الشهرية |
| `reports/ProductsReportCard.tsx` | 45 | الأصناف الأكثر بيعاً |
| `reports/HoursReportCard.tsx` | 37 | المبيعات حسب الساعة (بلا كتل مؤشرات) |
| `reports/InventoryReportCard.tsx` | 59 | تقييم المخزون + شارة «منخفض» |
| `reports/PurchasesReportCard.tsx` | 43 | المشتريات حسب المورّد |
| `reports/FinancialReportCard.tsx` | 35 | الملخص المالي + توزيع طرق الدفع |
| `reports/Metric.tsx` | 26 | `Metric` · `SummaryRow` · `METRICS_GRID` |
| `reports/format.ts` | 10 | `localIso` · نوع `Money` |

- بلا تغيير سلوكي: نفس مفاتيح i18n والنصوص والأنماط والصلاحيات، ونفس مسار `localIso`
  بمنطقة زمنية محلية، ونفس `money` (عملة الاستجابة أو SAR، لغة الواجهة)، والتقرير
  المعروض يتبع `data.report` كما كان، و`inventory` بلا مدى تاريخي كما كان.
- التحقق: `lint` 0/0 · `typecheck` (admin) · `build` (الخمس تطبيقات) ·
  **e2e كامل 24/24** بعد التفكيك (يشمل `reportscenter`: المبيعات المدفوعة + تصدير CSV/XLSX).

### 2026-12-04 — M1-ب: تفكيك `InventoryScreen.tsx` (484 سطراً)

الشاشة مالك الحالة والكتابة (354 سطراً)، والجدول والحوارات الستة في `screens/inventory/`:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `screens/InventoryScreen.tsx` | 354 | الحالة · الجلب والكتابة · شريط الأدوات · التركيب |
| `inventory/InventoryTable.tsx` | 91 | جدول الأرصدة + شارة المخزون المنخفض + إجراءات الصف |
| `inventory/AddItemDialog.tsx` | 94 | إضافة صنف (`AddItemForm` + patch) |
| `inventory/TransferDialog.tsx` | 85 | التحويل بين المخازن (D-23) |
| `inventory/RecountDialog.tsx` | 64 | إعادة الجرد |
| `inventory/MovementsDialog.tsx` | 59 | دفتر الحركات |
| `inventory/WasteDialog.tsx` | 57 | الهدر |
| `inventory/StockDialog.tsx` | 58 | الرصيد حسب المخزن |
| `inventory/WarehouseField.tsx` | 28 | منتقي المخزن المشترك |
| `inventory/units.ts` | 10 | `UNITS` · `isLow` |

- بلا تغيير سلوكي: نفس مفاتيح i18n والنصوص والأنماط، ونفس نداءات التوست
  والصلاحيات، و`note` يبقى حالة واحدة مشتركة بين الجرد/الهدر/التحويل كما كان،
  وحالة نموذج الإضافة تُصفَّر بنفس الحقول (الوحدة تبقى كما هي).
- التحقق: `lint` 0/0 · `typecheck` (admin) · `build` (الخمس تطبيقات) ·
  **e2e كامل 24/24** بعد التفكيك (يشمل إنشاء الصنف والتحويل والحركات).

### 2026-12-04 — M1-ب: تفكيك `SettingsScreen.tsx` (877 سطراً)

الشاشة صارت تركيباً رفيعاً (148 سطراً)، وكل بطاقة في ملفها مع الحالة التي تملكها:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `screens/SettingsScreen.tsx` | 148 | نموذج الإعدادات + تركيب البطاقات الأربع |
| `settings/types.ts` | 45 | `Settings` · `Metrics` |
| `settings/format.ts` | 20 | `formatBytes` · `errorText` |
| `settings/SystemStatusCard.tsx` | 97 | مؤشرات `/system/metrics` (عرض فقط) |
| `settings/PrintQueueCard.tsx` | 101 | طابور الطباعة (retry/cancel) |
| `settings/WarehouseCard.tsx` | 96 | إنشاء المخازن (`inventory.manage`) |
| `settings/backup/BackupCard.tsx` | 313 | الحالة + الأفعال + قائمة الأرشيف |
| `settings/backup/BackupScheduleForm.tsx` | 96 | نموذج الجدولة والاحتفاظ (عرضي) |
| `settings/backup/BackupDestinations.tsx` | 78 | الوجهات الإضافية (عرضي) |
| `settings/backup/BackupDrills.tsx` | 56 | تدريبات الاستعادة + PITR (عرضي) |

- بلا تغيير سلوكي: نفس مفاتيح i18n، نفس النصوص/الأنماط/الصلاحيات، ونفس مسار الاستيراد
  (`./screens/SettingsScreen`) في `App.tsx`.
- الشعار الوحيد المسموح أن يُنقل: `Input`/`Select` لم يعودا يحتاجهما `BackupCard`
  بعد فصل نموذج الجدولة.
- التحقق: `lint` 0 أخطاء/0 تحذيرات · `typecheck` (admin) · `build` (الخمس تطبيقات)
  · **حزمة e2e كاملة 24/24** بعد التفكيك (وليس فقط شاشة الإعدادات).

### 2026-12-04 — M1: تقسيم `reports/center.rs` (952 سطراً) إلى وحدات — مرحلتان

**المرحلة 1 — فصل التصدير:** `reports/center.rs` → `reports/center/mod.rs` +
`reports/center/export.rs` (`ExportQuery` · `csv_field` · `csv_bytes` · `xlsx_bytes` ·
معالج `export`). المسار كما هو: `GET /reports/export` عبر `export::export`.
بوابات المرحلة 1: `fmt` نظيف · `clippy -D warnings` نظيف · 29/29 + 25/25 أخضر.

**المرحلة 2 — فصل الحمّالات على مجال التقرير:**

| الملف | الأسطر | المحتوى |
|---|---|---|
| `center/mod.rs` | ~155 | `Table` · `ReportQuery` · معالجات القراءة الست · `router()` |
| `center/period.rs` | ~219 | `Range` · `resolve_range` (D-13) · `currency` · `PeriodTotals` · `compute_period_totals` · `f2`/`parse_date` |
| `center/sales.rs` | ~129 | `SalesRow` · `load_sales` |
| `center/products.rs` | ~87 | `ProductRow` · `load_products` |
| `center/hours.rs` | ~75 | `HourRow` · `load_hours` |
| `center/inventory.rs` | ~89 | `InventoryRow` · `load_inventory` |
| `center/purchases.rs` | ~69 | `SupplierRow` · `load_purchases` |
| `center/financial.rs` | ~60 | `load_financial` |

- المسارات السبعة لم تتغير حرفياً (`/reports/sales|products|hours|inventory|purchases|financial|export`)،
  والواجهة العامة `reports::center::router()` كما هي.
- **تحقق مزدوج:** 32/32 عنصراً أعلى المستوى قبل/بعد (`diff` فارغ)، ومقارنة أسطر الكود
  بعد استبعاد `use`/تعليقات: الفرق الوحيد هو إعادة تغليف rustfmt لثلاث تواقيع وسطر الراوتر.
- **حادثة موثقة:** السكربت الآلي الأول أسقط أجسام الدوال (خطأ في حساب حدود العناصر)؛
  استُعيدت النسخة الكاملة من فهرس git وأُعيد التقسيم بحدود صحيحة، والفحصان أعلاه هما
  ما يثبت عدم فقدان أي سطر. لا تغيير سلوكي.
- بوابات المرحلة 2: `fmt` · `clippy --locked -D warnings` · 29/29 وحدة · 25/25 تكامل
  (بما فيها `reports_center_exports_and_permissions`).

### 2026-12-04 — M1: تقسيم `backup.rs` (44KB) إلى `backup/`

**تقسيم ميكانيكي (لا تغيير سلوك ولا مسار API):** الملف الواحد الضخم صار
ستة ملفات، والكود منقول حرفياً بلا إعادة كتابة:

| الملف | الأسطر | المحتوى |
|---|---|---|
| `backup/mod.rs` | ~45 | توثيق الوحدة · `actor()` · تصدير `router` وباقي الواجهة العامة |
| `backup/api.rs` | ~530 | معالجات HTTP (backups · schedule · destinations · drills) + جدول المسارات |
| `backup/create.rs` | ~190 | `create_dump` + `copy_to_destinations` + `safe_filename` |
| `backup/retention.rs` | ~200 | `prune_backups` + `scheduler_loop`/`scheduler_tick` + `notify_alert` |
| `backup/restore.rs` | ~260 | تدريب الاستعادة `verify_restore` + `DrillBody` + `with_database_url` |
| `backup/pitr.rs` | ~75 | `pitr_status` (حالة PITR الفعلية من PostgreSQL) |

- الواجهة العامة بقيت كما هي حرفياً: `backup::router()` · `backup::create_dump` ·
  `backup::DumpResult` · `backup::prune_backups` · `backup::scheduler_loop` عبر
  `pub use` في `mod.rs`، فلم يتغير أي مسار API ولا استدعاء في `main.rs`/`lib.rs`.
- فحص الاكتمال: 32 عنصراً أعلى المستوى قبل التقسيم و32 بعده، `diff` فارغ (لا
  عنصر مفقود ولا مكرر). رؤية داخلية فقط: `pub(super)` لـ`verify_restore`
  و`pitr_status` و`DrillBody` لأن جدول المسارات في وحدة شقيقة.
- التحقق: `fmt` نظيف · `clippy --locked -D warnings` نظيف · 29/29 وحدة ·
  25/25 تكامل — قبل التقسيم وبعده.

### 2026-12-04 — M1: توحيد وحدات الكتالوج تحت `catalog/`

**إعادة هيكلة ميكانيكية (لا تغيير سلوك ولا مسار API):**
- `products.rs` → `catalog/products.rs` · `inventory.rs` → `catalog/inventory.rs` ·
  `purchasing.rs` → `catalog/purchasing.rs` + `catalog/mod.rs` للتوثيق والتجميع.
- `lib.rs`: `pub mod catalog;` واحدة بدل ثلاث، والراوتر صار
  `catalog::{products,inventory,purchasing}::router()`؛ أُبقيت alias خلفية
  `products`/`inventory`/`purchasing` لحفظ المسارات العامة.
- المستهلكون الخارجيون عن المجموعة استُدعوا عبر المسار الكانوني الجديد:
  `payments/service.rs` و`invoices/mod.rs` و`orders/mod.rs`
  (`crate::catalog::inventory::…`) و`catalog/purchasing.rs`
  (`crate::catalog::inventory::{post_movement_in, resolve_warehouse}`).
- التحقق: `fmt` نظيف · `clippy --locked -D warnings` نظيف · 29/29 وحدة ·
  25/25 تكامل · `cargo deny check` أخضر — قبل النقل وبعده بنفس الأرقام.

### 2026-12-04 — M1-أ: بوابة cargo-deny + توحيد وحدات التقارير

**بوابات جودة جديدة (CI):**
- `cargo deny check` أصبح حاجزاً فعلياً: advisories · licences · bans · sources
  عبر `server/deny.toml` (تراخيص permissive فقط، رفض registry/git مجهول، رفض
  wildcards). الحالة الآن: `advisories ok, bans ok, licenses ok, sources ok` وexit=0.
- `--locked` على clippy والاختبارات في CI، فلا ينزلق `Cargo.lock` بصمت في أي PR.
- `publish = false` على `server/Cargo.toml` (حزمة داخلية لا تُنشر على crates.io).

**sqlx offline — انحراف موثّق (ADR-008):** المشروع لا يستخدم `sqlx::query!`
  ونظائره إطلاقاً (كل الاستعلامات وقت تشغيل، والماكرو الوحيد `sqlx::migrate!`
  يُضمّن ملفات الترحيل محلياً). لذلك `cargo sqlx prepare` كان سينتج كاشاً
  فارغاً وبوابة لا يمكنها الفشل. البديل المطبّق: `--locked` + `cargo deny` +
  مجموعة التكامل على PostgreSQL حقيقي. أي PR يُدخل ماكرو استعلام يجب أن يضيف
  `.sqlx/` و`SQLX_OFFLINE=true` كما ينص الـADR.

**إعادة هيكلة ميكانيكية (لا تغيير سلوك ولا مسار API):**
- `reports.rs` → `reports/sales.rs` · `reports_center.rs` → `reports/center.rs` ·
  `finreports.rs` → `reports/financial.rs` + `reports/mod.rs` للتوثيق والتجميع.
- `lib.rs`: `pub mod reports;` واحدة بدل ثلاث وحدات، والمسارات في الراوتر صارت
  `reports::{sales,center,financial}::router()`؛ أُبقيت alias خلفية
  `reports_center`/`finreports` للتوافق.
- التحقق قبل وبعد: `fmt` نظيف · `clippy -D warnings` نظيف · 29/29 وحدة · 25/25 تكامل.

### 2026-12-04 — حزمة M0: خط أساس للإصدار + تحديث rand الأمني

**أدوات الإصدار:**
- `VERSION` مصدر وحيد للحقيقة + `scripts/check-versions.mjs` يفحص 14 ملفاً
  (الجذر · الحزم · التطبيقات · ملفات `tauri.conf.json` · `server/Cargo.toml`)
  ويُشغَّل في CI عبر `npm run version:check` بدل فحص Tauri وحده.
- وسم `v1.4.0-baseline` على main قبل أي إعادة هيكلة (خطة `docs/IMPROVEMENT-PLAN.md` §2).

**أمن/تبعيات:**
- `rand` 0.8 → 0.9.5 (يُستخدم في مكان واحد: `thread_rng()` → `rng()` في
  `auth::service::random_token`). **ملاحظة دقيقة:** نسخة `rand 0.8.8` تبقى في
  شجرة التبعيات لأن `sqlx-postgres 0.8.6` يثبّتها؛ إزالتها الكاملة تتطلب ترقية
  sqlx وليست ترقية التبعية المباشرة — لم تُنفَّذ هنا.
- `cargo audit` نظيف بعد التغيير (299 حزمة، بلا تحذير جديد).

**توثيق:**
- `docs/IMPROVEMENT-PLAN.md` + `docs/adr/ADR-007-all-in-one-installer.md`
  (مقترح، ينتظر P1+P2) + مهارة `restaurant-os-product-readiness`.
- إصلاح `server/.env.example` التالف (سطر مدموج `# With #` + تكرار كتلتي
  webhook/proxy + `ROS_SETUP_WIZARD` في سطر تعليق خاطئ).
- إزالة كلمة المرور الافتراضية من جدول الدخول في README، وتصحيح ترقيم §6
  المكرر في REMAINING-WORK ومراجع المراحل في README/INDEX.

### 2026-12-04 — جلسة إصلاحات حية + نطاق v1.1 (شاملة ما دُمج من الرانلات السابقة)

**إصلاحات اكتُشفت بالتشغيل الحي:**
- معالج التثبيت: مسار apiBase خاطئ كان يمنع إكمال الإعداد نهائيًا.
- POS: منتقي الإضافات لم يظهر — `GET /products/{id}` لم يكن يعيد `is_active`.
- تسميات شاشة الطاولات + زر Cancel الإنجليزي في إقفال Z + مسار المعالج في README.

**ميزات (تشغيل حي مُتحقق):**
- زر خروج في شاشة قفل POS (حساب بلا PIN لم يعد محبوسًا).
- تنبيه فشل النسخ الاحتياطي: `ROS_ALERT_WEBHOOK` (curl best-effort) + لافتة
  حمراء في الإعدادات عند فشل أحدث نسخة + الإشعار بالتعافي بعد فشل.
- دعم `ROS_TRUST_PROXY_HEADERS` لأخذ عنوان العميل من X-Forwarded-For (للحجب).
- aria-labels للأزرار الأيقونية (مستخدمون + كتالوج).

**Workstream 1 — نموذج الطلب الموحد (نطاق v1.1):**
- Migration جديدة `0015_order_source` + `0016_order_channel_devices`
  (لا تعديل على migrations مطبقة).
- عمود `orders.order_source` (pos|qr|kiosk|waiter|delivery) مشتق من هوية
  الجهاز الموثقة — لا يُقرأ من جسم الطلب إطلاقًا.
- جهازا `qr` و`kiosk` كنوعي أجهزة معتمدين بحدود صارمة: قراءة القائمة +
  إنشاء طلب + قراءة طلبه فقط — لا سرد لطلبات الآخرين، لا دفع، لا تعديل بعد
  الإنشاء، لا مسارات إدارية.
- فلتر القناة على `GET /orders` + `GET /reports/sales` (`source=`) مع
  تفصيل `by_channel` في التقرير.
- اختبار تكامل شامل `unified_order_source_channels`.

**أمن:** triage موثق لـ cargo-audit في `server/.cargo/audit.toml`
  (rsa/libsqlite3-sys عبر تعريفات sqlx معطلة — غير مترجمة إطلاقًا؛
  chrono/chrono-tz unmaintained بلا إصلاح متاح — قبول موثق).
 — إصلاحات مواصفة المعالجة الفنية v1.0

### أُصلح

- **ROS-SEC-001 — TLS في الإنتاج**: وضع تشغيل صريح `ROS_ENV` (`development`/`production`، الافتراضي حسب بناء release). في production يرفض الإقلاع بلا TLS أصلي وبلا `ROS_TLS_PROXY=true`، ويرفض `ROS_PUBLIC_URL` غير `https://`. لا رجوع صامت من HTTPS إلى HTTP. اختبارات وحدة لسياسة النقل (`config::tests`).
- **ROS-SEC-002 — CORS**: `ROS_ALLOWED_ORIGINS` إلزامية في production، وكل أصل يُحلَّل عند الإقلاع؛ قيمة غير صالحة تُفشل الإقلاع بدل إسقاطها الصامت بـ`filter_map`. development يحتفظ بالنمط المتساهل مع تحذير مسجّل.
- **ROS-OPS-001 — معالج التثبيت**: قراءة `ROS_SETUP_WIZARD` **قبل** قرار كلمة مرور Bootstrap؛ مع المعالج لا تُطلب `ROS_ADMIN_PASSWORD` ولا تُستخدم، فلا يوجد مالك افتراضي بكلمة مرور معروفة. اختبارات للحالتين.
- **ROS-SEC-003 — Rate limiting**: حدود منفصلة لـpassword/PIN/refresh/setup فوق حد IP، مع تنظيف السجلات المنتهية (لا نمو لـHashMap)، وقفل تدريجي مرتبط بالحساب (60 ثانية تتضاعف حتى 15 دقيقة)، وخنق لكل حساب (10 محاولات/5 دقائق) لا يمنح مهاجماً قفلاً طويلاً. الحدود قابلة للضبط بمتغيرات موثقة.
- **ROS-PRINT-001 — حجز ذري للطباعة**: ترحيل `0014`: حالات `claimed`/`sending`، `claimed_by`/`claimed_at`/`lease_expires_at`، `dedupe_key` فريد جزئي. `POST /print/jobs/claim` يحجز بـ`FOR UPDATE SKIP LOCKED`؛ المرسل المباشر وكل وكيل LAN يستخدمان السبول نفسه، والمهمة لا تُنفَّذ مرتين، وسقوط العامل يعيد المهمة بعد انتهاء Lease. `sent` = تسليم للمقبس لا طباعة ورقية.
- **ROS-PRINT-002 — وكيل الطباعة**: الاعتماد على دورة الكتابة المحلية (write callback / `finish`) بدل انتظار حدث `end` من الطابعة، مع مهلة و`error`/`close`، فلا تعلق مهمة على طابعة لا ترسل FIN.
- **ROS-LOC-001 — MAD والمنطقة الافتراضية**: تثبيت مغربي جديد = `MAD` + `Africa/Casablanca` (معالج التثبيت، صفحة `/setup`، والافتراضيات)، مع تحقق من وجود العملة. ترحيل `0013` يعيد تهيئة الصف الافتراضي **فقط** حين لا يوجد مستخدمون ولا مدفوعات؛ لا تُعاد كتابة عملة قاعدة بدأت التداول.
- **ROS-LOC-002 — IANA TZDB**: وحدة `time` على `chrono-tz`: تحقق عند الحفظ (Settings/Setup) ورفض المنطقة غير المعروفة، حدود اليوم المحلي → UTC مع تغيّر التوقيت، وتجميع SQL بـ`AT TIME ZONE` بدل الإزاحة الثابتة. اختبارات لتغيّر توقيت المغرب وتلاصق النوافذ.
- **ROS-OPS-002 — دورة حياة الخادم**: قسم جديد في `docs/OPERATIONS.md` (خدمة نظام، إيقاف رشيق، تحديث، فحص صحة، إعادة اتصال) وتوضيح أن أغلفة Tauri تستضيف الواجهة فقط.
- **الوثائق**: `docs/API.md` (نقطة الحجز)، `.env.example` و`docs/OPERATIONS.md` (المتغيرات الجديدة)، و`docs/DECISIONS.md` (D-24…D-27).

## [1.4.0] — 2026-12-03 — مخزون بمستوى المخزن والتحويلات

### أُضيف

- **مخزون بمستوى المخزن (H-6 / المواصفة §10, D-23)** — ترحيل `0012`: كيان `warehouses` (كود فريد وفهرس فريد جزئي يضمن مخزناً افتراضياً واحداً، `MAIN` مُهيّأ)، وجدول `stock_levels` (`(warehouse_id, inventory_item_id)`)، و`warehouse_id` على `stock_movements` و`purchase_orders`، ونوع حركة `transfer`.
- `inventory_items.current_qty` يبقى **الإجمالي العالمي** = مجموع مستويات المخازن، فتبقى التقارير والتنبيهات وهروب D-11 كما هي. كل حركة تكتب في نفس المعاملة: الحركة + مستوى المخزن + الإجمالي.
- نقاط جديدة: `GET/POST /warehouses`، `GET /inventory/{id}/stock` (رصيد لكل مخزن + الإجمالي)، `POST /inventory/transfers` (نقلتان بمرجع `transfer` واحد)، و`?warehouse_id=` في `/inventory/movements`. الجرد والهالك والافتتاحي تقبل `warehouse_id` (الافتراضي `MAIN`).
- أوامر الشراء تحمل `warehouse_id` وتستلم في مخزنها؛ `POST /purchase-orders` يقبل المخزن.
- **واجهة المخازن**: بطاقة "المخازن" في Settings — قائمة المخازن (الرمز/الاسم/الافتراضي/عدد الأصناف) وإنشاء مخزن، مع أنواع `Warehouse`/`ItemStock` ومفاتيح `warehouses.*` بالعربية والإنجليزية.
- **شاشة المخزون متعددة المخازن**: اختيار المخزن في الإضافة/الجرد/الهالك، عرض كود المخزن في كل حركة، زر **تحويل** بين المخازن (`POST /inventory/transfers`)، وزر **الرصيد حسب المخزن** (`GET /inventory/{id}/stock`) مع الإجمالي العالمي — `StockMovement.warehouse_id` و`ref_type: transfer` في الأنواع.
- **جودة الكود**: `cargo clippy --all-targets -- -D warnings` صار بوابة CI — أُزيلت كل التحذيرات (auto-deref، `clone` على Copy، `repeat_n`، إغلاق زائد، سطر `format!`) مع السماح الموثّق لنوعي `type_complexity`/`too_many_arguments` فقط (tuples `sqlx::query_as` و`post_movement`).
- **إصلاح شاشة المستخدمين**: `GET /users` لم يكن يُرجع `roles` لكل مستخدم، فكانت `UsersScreen` تُسقط الصفحة بـ`Cannot read properties of undefined (reading 'map')`. أُضيف الأدوار إلى عقد القائمة (باستعلام واحد مجمّع)، وكشفه اختبار E2E جديد.
- **أداة اختبار حمل قراءة/كتابة** (`tools/loadtest`، Node بلا تبعيات): تسجّل الدخول بجهاز مقرون وتضرب مسارات القراءة (كتالوج/طاولات/طلبات/health) بتزامن ومدة قابلين للضبط، وتطبع rps ونسب p50/p95/p99 ونسبة الأخطاء، وتفشل (exit 1) عند تجاوز `ROS_MAX_ERROR_RATE` أو `ROS_MAX_P95_MS`. قياسات: debug/8 عمال = 170.2 req/s (p95 100.4ms)، **release/8 = 406.6 req/s (p95 34.3ms)**، وrelease/32 = 399.5 req/s (p95 158.9ms — إشباع)، و0 أخطاء في الجميع. أضيف وضع `ROS_MODE=write` الذي ينفّذ دورة POS كاملة (إنشاء→إرسال→دفع) بتزامن حقيقي: 403 دورة بلا خطأ، حتى 20.9 طلب/ثانية وp95 1.27s، مع تطابق تام (403 طلب/فاتورة/دفعة). لا يبدأ إلا بـ`ROS_ALLOW_WRITE_LOAD=1`.
- **وكيل الطباعة يعمل خلف بوابة الأجهزة (إصلاح)**: كان يسجّل الدخول باسم/كلمة مرور بلا جهاز، فترفضه أي تثبيت فيه جهاز معتمد (403). أُضيف `ROS_DEVICE_ID`/`ROS_DEVICE_TOKEN` (جهاز مقرون ومفوّض)، وعند غيابهما يخرج بالرمز 2 ويطبع خطوات القرن بدل رسالة 403 مبهمة. موثّق في README الوكيل و`OPERATIONS.md` §4.3.
- **اختبار E2E للطباعة الحقيقية** (`printing.spec.ts`): يشغّل الوكيل الفعلي ضد مستمع TCP بديل للطابعة ويتحقق من ESC/POS و`INV-…`، ومن أن السبول صار `sent` بلا `pending`؛ وحالة الفشل المغلق دون جهاز. الحزمة الآن 17/17.
- **اختبار E2E لمركز التقارير** (`reports-center.spec.ts`): المبيعات/المنتجات/الساعات/المشتريات/المالي على بيانات POS الحقيقية، وتحقّق أن تصدير CSV يبدأ بختم UTF-8 BOM ويحوي المبلغ، وأن XLSX ملف ZIP حقيقي. الحزمة الآن 15/15.
- **اختبارات E2E للأدوار والصلاحيات** (`roles.spec.ts`): إنشاء مستخدم ودور من الشاشات، ثبات مصفوفة الصلاحيات بعد إعادة التحميل، وفرض الصلاحيات على جلسة Cashier (تنقل مقيّد + 403 من `/users` و200 من `/orders`). الحزمة الآن 14/14.
- **TLS أصلي للشبكة المحلية (يغلق D-20/بند التشفير)**: `ROS_TLS_CERT` + `ROS_TLS_KEY` يجعلان الخادم يخدم **HTTPS/WSS** مباشرة عبر rustls (`axum-server`)، بلا وكيل عكسي. إعداد أحدهما فقط يرفض الإقلاع برسالة صريحة (fail-closed)؛ وغيابهما يبقي HTTP كما هو. وحدة اختبار لزوج الشهادات، وتوثيق في `OPERATIONS.md` §8.
- **اختبارات E2E آلية (Playwright)**: `npm run e2e` — قاعدة `restaurant_os_e2e` تُنشأ وتُحذف تلقائياً (قاعدة التطوير لا تُلمس)، خادم Rust حقيقي + Vite، دخول واحد مع bootstrap الجهاز ثم إعادة استخدام الجلسة. التغطية: الدخول، بقاء النوافذ داخل إطار العرض (حارس انحدار لعيب القصّ)، إنشاء مخزن وصنف، التحويل بين المخازن مع ثبات الإجمالي، وحوار الحركات؛ **دورة POS** (فتح طاولة → صنف → إرسال للمطبخ → دفع → فاتورة `INV-…` → مكتمل) و**دورة KDS** (تذكرة → بدء التحضير → جاهزة) مع بذر الكتالوج/الطاولات واعتماد جهازي `pos`/`kds` عبر الـAPI، وشاشة **الأجهزة** (قرن → تفويض → إلغاء)، وتقريري **X/Z** الماليين (X يعكس فاتورة POS، والإقفال يصدر `Z-0001`) — **11/11**.
- اختبار تكاملي `warehouse_levels_and_transfers`: الافتراضي الفريد، مخزنان، افتتاحي في مخزن محدد، تحويل بنقلتين بمرجع واحد، رفض تحويل يتجاوز الرصيد بـ400، استلام في مخزن الأمر، جرد حسب المخزن، وثبات `current_qty = SUM(stock_levels)` — المجموع **12 وحدة + 21 تكامل**.

### أُصلح

- **النوافذ (Dialogs) كانت تُقصّ أعلى الشاشة**: أنيميشن `ros-anim-in` على حاوية الشاشة ينتهي بـ`transform`، فصار الحاوية المرجعية لعناصر `position: fixed` فانحصر الـoverlay في ارتفاع المحتوى. `Dialog` أصبح يُرسم عبر `createPortal` في `document.body`، فعادت كل النوافذ متمركزة وكاملة في كل الشاشات (واكتُشف ذلك بالتحقق البصري الفعلي لا بالبناء).

## [1.3.0] — 2026-12-03 — دفتر الأستاذ + المرحلة 9: النسخ المجدول والاستعادة المتحققة

### أُضيف

- **دفتر الأستاذ العام (قيود مزدوجة)** — ترحيل `0008`: دليل حسابات مُهيّأ (نقد/بنك/مخزون/ذمم موردين/ضريبة/عربون عملاء/إيرادات/خصومات)، قيود مربوطة بمصدرها، رفض القيد غير المتوازن `422` مع الفرق، تحقق من المجموع المخزَّن داخل نفس Transaction، منع الترحيل المكرر بفهرس فريد، تصحيح بالعكس فقط، وإقفال فترات محاسبية. الترحيل التلقائي داخل معاملة المصدر: الدفعة، الفاتورة، استلام الشراء، وإلغاء الفاتورة. صلاحيات `ledger.view/post/close` وشاشة Ledger في Administration (D-16).
- **نسخ مجدول + سياسة احتفاظ** — ترحيل `0009`: جدول `backup_settings` (مفعّل/فاصل بالساعات/الاحتفاظ بالعدد والأيام) ومهمة tokio داخل الخادم تطبّقها كل دقيقة مع تسجيل آخر تشغيل ونتيجته؛ رفض تفعيل جدولة بلا قاعدة احتفاظ؛ `POST /system/backups/prune` لتطبيقها فوراً (D-17).
- **وجهات إضافية** — `backup_destinations` و`backup_copies`: نسخ كل أرشيف ناجح إلى كل وجهة مفعّلة (USB/NAS) مع **التحقق من بصمة SHA-256 بعد النسخ** وتسجيل الفشل لكل وجهة.
- **تدريب استعادة متحقق** — `POST /system/backups/{id}/verify-restore` يستعيد الملف فعلياً بـ`psql` في قاعدة مؤقتة، يتحقق من إصدار الترحيلات وعدد الجداول والسجلات، يحذف القاعدة المؤقتة، ويسجّل النتيجة في `restore_drills`؛ `GET /system/backups/pitr` يبلّغ عن `archive_mode` وWAL والتدريبات الناجحة ولا يقول `pitr_ready` إلا بشرطين (D-19).
- **معالج التثبيت** — `ROS_SETUP_WIZARD=true` يوقف إنشاء المالك من متغيرات البيئة، ويقدّم `/setup` (صفحة عربية/إنجليزية مكتفية ذاتياً بلا إنترنت) و`POST /setup/initialize` الذي يُنشئ المالك وبيانات المطعم (الاسم/المنطقة الزمنية/العملة/الضريبة) في معاملة واحدة ثم يُغلق نهائياً (D-18).
- **مراقبة تشغيلية** — `/system/metrics` يوسَّع بحجم القاعدة واتصالاتها وإصدار المخطط وحالة النسخ والجدولة وطابور الطباعة وقيود الأستاذ، وبطاقة "حالة النظام" في شاشة Settings.
- **وكيل طباعة LAN** (`tools/print-agent`) — عميل نحيف بلا تبعيات يسحب مهام السبول، يرسلها للطابعة على 9100، ويؤكد `sent/failed` عبر الواجهة الموثقة.
- **المرحلة 10 (أدوات التغليف)** — `scripts/package.sh` لبناء حزم Tauri لكل منصة، أيقونات نهائية تشمل `.icns` حقيقياً و1024px، وبيانات حزمة كاملة (الناشر/الفئة/الوصف) في `tauri.conf.json`، ووثيقة [RELEASE.md](RELEASE.md).
- اختباران تكامليان جديدان: `scheduled_backup_retention_destinations_and_restore_drill` (جدولة، احتفاظ، نسخ لوجهة، استعادة فعلية) و`install_wizard_creates_owner_only_once` — المجموع **7 وحدة + 16 تكامل**. الاختبارات صارت تقبل `ROS_TEST_DATABASE_URL`/`ROS_TEST_ADMIN_URL` للعمل ضد PostgreSQL المشروع في Docker.

### تغيّر

- `docs/STATUS.md` و`docs/REMAINING-WORK.md` و`docs/API.md` و`docs/OPERATIONS.md` و`docs/TESTING.md` محدَّثة بحالة المرحلة 9 والأدلة الجديدة.

## [1.2.0] — 2026-12-03 — المرحلة 8: مركز التقارير والتصدير

### أُضيف

- **ستة تقارير خادمية**: `/reports/sales` (يومي/شهري)، `/reports/products`، `/reports/hours`، `/reports/inventory`، `/reports/purchases`، `/reports/financial` — بفلترة `from`/`to` حسب توقيت المطعم وبصلاحية `reports.view`.
- **التصدير**: `/reports/export?report=&format=csv|xlsx` — CSV بترميز UTF-8 مع BOM (عربية سليمة في Excel)، وXLSX حقيقي عبر `rust_xlsxwriter`، بصلاحية مستقلة `reports.export`.
- شاشة **Reports** في Administration بستة تبويبات ومدى تاريخي وتصدير مباشر، ومفاتيح ar/en، ودالة تنزيل مصادَقة في `api-client`.
- اختبار تكاملي `reports_center_exports_and_permissions`: مطابقة التقرير المالي مع X، دقة المبيعات/المنتجات/الساعات/المخزون/المشتريات، سلامة CSV (BOM) وXLSX (ZIP)، وفصل صلاحية التصدير — المجموع **7 وحدة + 13 تكامل**.
- اعتماد `rust_xlsxwriter = 0.105` لتوليد ملفات Excel على الخادم.

### صُحّح

- **تنسيق العملة في شاشة Reports**: كانت القيم تُنسَّق بلغة المتصفح مع رمز العملة الخام (`SAR 302.50`)، فصارت تستخدم `formatMoney` من `@ros/i18n` بلغة الواجهة (`‏302.50 ر.س.‏`) مثل بقية الشاشات (المواصفة §15.2). الأرقام نفسها لم تتغيّر.

## [1.1.0] — 2026-12-03 — المرحلة 7: الموظفون والعملاء والورديات

### أُضيف

- **ملف الموظفين**: جدول `employees` برقم وظيفي متسلسل، ربط اختياري واحد بحساب دخول، تفعيل/إيقاف وأرشفة ناعمة، ونقاط `/employees` بصلاحيات `employees.view/manage`.
- **الورديات**: جدول `shifts` برصيد بداية، وردية واحدة مفتوحة (فهرس فريد جزئي)، فتح/إقفال بمطابقة نقدية (رصيد البداية + النقد − الاستردادات) وحفظ المتوقع/المعدود/الفرق؛ `orders.shift_id` و`payments.shift_id` يُملآن تلقائياً من الوردية المفتوحة (D-14).
- **العملاء**: جدول `customers` بهاتف فريد وملف أساسي (اسم/هاتف/بريد/ملاحظات) وأرشفة ناعمة — بلا نقاط ولاء (المواصفة §24).
- شاشات Administration: **Employees · Shifts · Customers** مع مفاتيح ترجمة ar/en، وصلاحيات مركزية جديدة ممنوحة لأدوار HR Manager وManager وCashier وWaiter.
- اختباران تكامليان جديدان على PostgreSQL حقيقية: `shift_lifecycle_and_cash_reconciliation` و`employees_and_customers_crud` — المجموع الآن **7 وحدة + 12 تكامل**.
- قراران موثقان: D-14 (الورديات اختيارية) وD-15 (استقلال إقفال الوردية عن X/Z).

## [1.0.1] — 2026-12-03 — حزمة التوثيق

### أُضيف

- `docs/SPECIFICATION.md` — الخط الأساس المعتمد للمتطلبات (المستند المرجعي الأول) بترتيب موحد، مع الإشارة إلى `.github/skills/` كمصدر حرفي.
- `docs/STATUS.md` — تقرير حالة التنفيذ للمراحل 1–6 مع مصفوفة تتبع: مجال المواصفة ↔ الحالة ↔ الدليل.
- `docs/REMAINING-WORK.md` — ما تبقّى: المراحل 7–10 بمعايير قبول، دفتر الأستاذ العام، القرارات المعلّقة D-1…D-13، فجوات المواصفة، حدود معروفة.
- `docs/OPERATIONS.md` — دليل التشغيل: متغيرات البيئة، المنافذ، العمليات اليومية (X/Z، أجهزة، طباعة، مخزون)، الاستعادة اليدوية خطوة بخطوة، استكشاف الأخطاء، الفحوص الدورية.
- `docs/TESTING.md` — تقرير الاختبارات: 7 وحدة + 10 تكامل بالأسماء وما يثبته كل اختبار، جولة E2E موثقة، حدود التغطية، عهد الـ PR الجديد.
- `docs/CHANGELOG.md` (هذا الملف) و`docs/INDEX.md` — سجل الإصدارات وفهرس الوثائق.

### صُحّح

- README الجذري: عنوان "Implemented in this delivery" كان يذكر Phases 1–3 بينما الوثيقة نفسها تسرد إنجاز المراحل 4–6 أيضاً — وحّد إلى Phases 1–6 وأضيف روابط الوثائق الجديدة.

## [1.0.0] — 2026-12-02 — التسليم الأول: المراحل 1–6

### أُضيف

- **المرحلة 1 — الأساس**: Monorepo، خادم Rust/axum وحدوي، ترحيلات SQLx مضمّنة، مغلّف استجابة موحد بـ request_id، سجلات مهيكلة، Docker Compose، CI.
- **المرحلة 2 — الأمن والإدارة**: argon2id (كلمة مرور + PIN) بقفل 5 محاولات، جلسات JWT 15 دقيقة مع تدوير Refresh ذري، بوابة أجهزة بإقلاع أول-تشغيل (ADR-004)، RBAC مركزي 22 صلاحية × 9 أدوار + تجاوزات، سجلات تدقيق، إدارة مستخدمين/أدوار/أجهزة.
- **المرحلة 3 — نواة POS**: كتالوج، أقسام وطاولات بسجل حالة، دورة طلب كاملة مع تحويل/تقسيم/دمج (D-1…D-4)، مجاميع خادمية NUMERIC/string (ADR-003)، خصومات مصرّح بها (D-8)، مدفوعات Idempotent (D-9)، فواتير `INV-YYYY-NNNNNN`، إلغاء فاتورة = استرداد موثق (D-5)، أحداث WebSocket.
- **المرحلة 4 — المطبخ والطباعة**: تطبيق KDS ثالث (منفذ 5175) بتذاكر WebSocket حية + Bump/Recall/إعادة إطلاق (D-2)، بنّاءات ESC/POS خادمية بعربية CP1256، Spool مهام + إرسال TCP 9100 + نقطة `/raw` لأي وكيل + Reprint مدقَّق (ADR-005).
- **المرحلة 5 — المخزون والمشتريات**: دفتر حركات كامل، ربط مكونات وخصم تلقائي عند الإتمام (D-11: النقص يحذّر لا يمنع)، جرد/هالك، أحداث نقص، مورّدون وأوامر شراء باستلام جزئي (D-12).
- **المرحلة 6 — الإقفال المالي والنسخ الاحتياطي**: تقرير X حي، إقفال Z معاملاتي برقم متسلسل ونافذة من آخر Z (D-13/ADR-006)، مطابقة نقدية واعية بالاستردادات، سجل Z؛ نسخ pg_dump ببصمة SHA-256 + تنزيل وحذف.
- **إعادة التصميم "Showake"**: سمتا `#0D0D0F`/`#F97316` + فاتح دافئ مع استمرارية، شريط جانبي مستدير قابل للطي، KPI/BarChart/ArcGauge/ThemeToggle/ClockWidget، إصلاحات RTL، أرقام كلها خادمية (D-10).
- **التحقق**: 7 اختبارات وحدة + 10 تكامل على PostgreSQL حقيقية + جولة E2E بالمتصفح موثقة بـ 20 لقطة في `docs/screenshots/` + بناء إنتاجي أخضر.
- حزمة مهارات المشروع الأصلية كنص حرفي في `.github/skills/`، وقرارات ADR-001…006 وD-1…D-13 موثقة في `docs/adr/` و`docs/DECISIONS.md`.

### معلوم

- دفتر الأستاذ العام، الموظفون/العملاء، مركز التقارير والتصدير، النسخ المجدول/PITR، معالج التثبيت، وحزم توزيع المنصات — **مراحل 7–10** (راجع `docs/REMAINING-WORK.md`).
- خارج النطاق بخط الأساس: وضع Offline بالعميل، المزامنة، تعدد الفروع/المستأجرين، الوصفات وتكلفة الطعام، الولاء، التكاملات الخارجية، تعدد العملات.
