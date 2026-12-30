import React, { Suspense, lazy, useCallback, useEffect, useState } from 'react';
import { Spin } from 'antd';
import { api } from './api';
import type { AuthStatus } from './types';

const AdminDashboard = lazy(() =>
  import('./pages/AdminDashboard').then((m) => ({ default: m.AdminDashboard }))
);
const AuthPage = lazy(() =>
  import('./pages/AuthPage').then((m) => ({ default: m.AuthPage }))
);
const LookupOddsPage = lazy(() =>
  import('./pages/LookupOddsPage').then((m) => ({ default: m.LookupOddsPage }))
);
const McRemotePage = lazy(() =>
  import('./pages/McRemotePage').then((m) => ({ default: m.McRemotePage }))
);
const StageScreenPage = lazy(() =>
  import('./pages/StageScreenPage').then((m) => ({ default: m.StageScreenPage }))
);

function parseSessionRoute(pathname: string, prefix: string): string | null {
  const match = pathname.match(new RegExp(`^${prefix}/([^/]+)/?$`));
  return match ? decodeURIComponent(match[1]) : null;
}

const PageLoader: React.FC = () => (
  <div style={{ minHeight: '100vh', display: 'grid', placeItems: 'center' }}>
    <Spin size="large" />
  </div>
);

export const App: React.FC = () => {
  const [pathname, setPathname] = useState(window.location.pathname);
  const [auth, setAuth] = useState<AuthStatus | null>(null);

  const isPublicStage = pathname === '/stage' || pathname.startsWith('/stage/');
  const isPublicLookup = pathname === '/lookup' || pathname.startsWith('/lookup/');

  const navigate = useCallback((path: string) => {
    if (window.location.pathname !== path) {
      window.history.pushState({}, '', path);
    }

    setPathname(path);
  }, []);

  const refreshAuth = useCallback(async () => {
    try {
      setAuth(await api.authStatus());
    } catch {
      setAuth({ has_users: true, authenticated: false, username: null, role: null });
    }
  }, []);

  useEffect(() => {
    const onPop = () => setPathname(window.location.pathname);
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, []);

  useEffect(() => {
    if (!isPublicStage && !isPublicLookup && !auth) {
      void refreshAuth();
    }
  }, [auth, isPublicLookup, isPublicStage, refreshAuth]);

  const handleLogout = async () => {
    await api.logout().catch(() => undefined);
    await refreshAuth();
    navigate('/login');
  };

  // Public routes that never need auth status check (fast path for 1,000+ concurrent users)
  if (isPublicStage) {
    return (
      <Suspense fallback={<PageLoader />}>
        <StageScreenPage initialSessionKey={parseSessionRoute(pathname, '/stage')} />
      </Suspense>
    );
  }

  if (isPublicLookup) {
    return (
      <Suspense fallback={<PageLoader />}>
        <LookupOddsPage
          initialSessionKey={parseSessionRoute(pathname, '/lookup')}
          onNavigate={navigate}
        />
      </Suspense>
    );
  }

  if (!auth) {
    return <PageLoader />;
  }

  if (pathname === '/mc' || pathname.startsWith('/mc/')) {
    return (
      <Suspense fallback={<PageLoader />}>
        <McRemotePage
          initialSessionKey={parseSessionRoute(pathname, '/mc')}
          isAdmin={auth.authenticated}
          onNavigate={navigate}
        />
      </Suspense>
    );
  }

  // First-run setup or login
  if (!auth.has_users) {
    return (
      <Suspense fallback={<PageLoader />}>
        <AuthPage
          mode="setup"
          database={auth.database}
          onSuccess={() => {
            void refreshAuth();
            navigate('/');
          }}
        />
      </Suspense>
    );
  }

  if (!auth.authenticated || pathname === '/login' || pathname === '/setup') {
    if (auth.authenticated && (pathname === '/login' || pathname === '/setup')) {
      navigate('/');
      return null;
    }

    return (
      <Suspense fallback={<PageLoader />}>
        <AuthPage
          mode="login"
          onSuccess={() => {
            void refreshAuth();
            navigate('/');
          }}
        />
      </Suspense>
    );
  }

  return (
    <Suspense fallback={<PageLoader />}>
      <AdminDashboard
        username={auth.username ?? 'admin'}
        role={auth.role ?? 'admin'}
        branchId={auth.branch_id ?? null}
        branchName={auth.branch_name ?? null}
        database={auth.database}
        onLogout={() => void handleLogout()}
        onNavigate={navigate}
      />
    </Suspense>
  );
};
