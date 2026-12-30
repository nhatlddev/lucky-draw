import React, { useCallback, useEffect, useState } from 'react';
import { Spin } from 'antd';
import { api } from './api';
import type { AuthStatus } from './types';
import { AdminDashboard } from './pages/AdminDashboard';
import { AuthPage } from './pages/AuthPage';
import { LookupOddsPage } from './pages/LookupOddsPage';
import { McRemotePage } from './pages/McRemotePage';
import { StageScreenPage } from './pages/StageScreenPage';

function parseSessionRoute(pathname: string, prefix: string): number | null {
  const match = pathname.match(new RegExp(`^${prefix}/(\\d+)/?$`));
  return match ? Number(match[1]) : null;
}

export const App: React.FC = () => {
  const [pathname, setPathname] = useState(window.location.pathname);
  const [auth, setAuth] = useState<AuthStatus | null>(null);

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
    void refreshAuth();
    const onPop = () => setPathname(window.location.pathname);
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, [refreshAuth]);

  const handleLogout = async () => {
    await api.logout().catch(() => undefined);
    await refreshAuth();
    navigate('/login');
  };

  if (!auth) {
    return (
      <div style={{ minHeight: '100vh', display: 'grid', placeItems: 'center' }}>
        <Spin size="large" />
      </div>
    );
  }

  // Public routes (no login required)
  if (pathname === '/stage' || pathname.startsWith('/stage/')) {
    return <StageScreenPage initialSessionId={parseSessionRoute(pathname, '/stage')} />;
  }

  if (pathname === '/lookup' || pathname.startsWith('/lookup/')) {
    return <LookupOddsPage onNavigate={navigate} />;
  }

  if (pathname === '/mc' || pathname.startsWith('/mc/')) {
    return (
      <McRemotePage
        initialSessionId={parseSessionRoute(pathname, '/mc')}
        isAdmin={auth.authenticated}
        onNavigate={navigate}
      />
    );
  }

  // First-run setup or login
  if (!auth.has_users) {
    return (
      <AuthPage
        mode="setup"
        database={auth.database}
        onSuccess={() => {
          void refreshAuth();
          navigate('/');
        }}
      />
    );
  }

  if (!auth.authenticated || pathname === '/login' || pathname === '/setup') {
    if (auth.authenticated && (pathname === '/login' || pathname === '/setup')) {
      navigate('/');
      return null;
    }

    return (
      <AuthPage
        mode="login"
        onSuccess={() => {
          void refreshAuth();
          navigate('/');
        }}
      />
    );
  }

  return (
    <AdminDashboard
      username={auth.username ?? 'admin'}
      database={auth.database}
      onLogout={() => void handleLogout()}
      onNavigate={navigate}
    />
  );
};
