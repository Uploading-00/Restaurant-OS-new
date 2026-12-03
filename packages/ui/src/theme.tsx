/** Theme: light/dark context, OS default, persistence and toggle. */
import React, {
  Component,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
} from 'react';
import { MotionConfig, motion } from 'framer-motion';
import { Moon, Sun } from 'lucide-react';

// ---------------------------------------------------------------------------
// Theme (light/dark with smooth transitions, persisted)
// ---------------------------------------------------------------------------

export type Theme = 'dark' | 'light';

const THEME_KEY = 'ros.theme';

interface ThemeCtx {
  theme: Theme;
  toggle: () => void;
}

const ThemeContext = createContext<ThemeCtx>({ theme: 'dark', toggle: () => undefined });

function initialTheme(): Theme {
  const stored = localStorage.getItem(THEME_KEY);
  if (stored === 'light' || stored === 'dark') return stored;
  // No explicit choice yet: follow the OS preference and do not persist
  // anything until the user actually toggles.
  return window.matchMedia?.('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
}

/**
 * Catches a render error in any screen so a bad payload shows a message and a
 * retry instead of a white window mid-service.
 */
export class ErrorBoundary extends Component<
  { children: React.ReactNode },
  { error: Error | null }
> {
  state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  componentDidCatch(error: Error) {
    console.error('render error', error);
  }

  render() {
    if (this.state.error) {
      return (
        <div style={{ padding: 24 }}>
          <h2 style={{ marginTop: 0 }}>{this.state.error.message}</h2>
          <button className="ros-btn ros-btn--primary" onClick={() => this.setState({ error: null })}>
            ↻
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

export function ThemeProvider({ children }: { children: React.ReactNode }) {
  const [theme, setTheme] = useState<Theme>(initialTheme);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  const toggle = useCallback(() => {
    setTheme((current) => {
      const next: Theme = current === 'dark' ? 'light' : 'dark';
      localStorage.setItem(THEME_KEY, next);
      return next;
    });
  }, []);
  return (
    <ThemeContext.Provider value={{ theme, toggle }}>
      {/* Honour prefers-reduced-motion for every framer-motion animation. */}
      <MotionConfig reducedMotion="user">{children}</MotionConfig>
    </ThemeContext.Provider>
  );
}

export function useTheme() {
  return useContext(ThemeContext);
}

/** Animated sun/moon switch (Apple-style rotation + scale). */
export function ThemeToggle() {
  const { theme, toggle } = useTheme();
  const dark = theme === 'dark';
  return (
    <button className="ros-icon-btn" onClick={toggle} aria-label={dark ? 'light mode' : 'dark mode'} title={dark ? 'Light' : 'Dark'}>
      <motion.span
        key={theme}
        initial={{ rotate: -90, opacity: 0, scale: 0.6 }}
        animate={{ rotate: 0, opacity: 1, scale: 1 }}
        transition={{ type: 'spring', stiffness: 300, damping: 22 }}
        style={{ display: 'flex' }}
      >
        {dark ? <Sun size={17} /> : <Moon size={17} />}
      </motion.span>
    </button>
  );
}
