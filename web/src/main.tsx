import React from 'react';
import ReactDOM from 'react-dom/client';
import { ConfigProvider } from 'antd';
import viVN from 'antd/locale/vi_VN';
import zhTW from 'antd/locale/zh_TW';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App } from './App';
import { I18nProvider, useI18n } from './i18n';
import './styles.css';

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      refetchOnWindowFocus: false,
      retry: 1,
    },
  },
});

const ThemedApp: React.FC = () => {
  const { locale } = useI18n();
  return (
    <ConfigProvider
      locale={locale === 'zh-TW' ? zhTW : viVN}
      theme={{
        token: {
          colorPrimary: '#c01e26',
          colorInfo: '#cc9326',
          colorWarning: '#cc9326',
          colorSuccess: '#2b7a40',
          colorBgLayout: '#fdf9f2',
          colorBorder: '#ebdfd0',
          colorTextBase: '#2c1810',
          borderRadius: 10,
          fontFamily:
            '-apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Noto Sans TC", "Noto Sans", "Microsoft JhengHei", "Helvetica Neue", Arial, sans-serif',
        },
        components: {
          Button: {
            fontWeight: 600,
          },
          Table: {
            headerBg: '#fdfaf5',
            headerColor: '#2c1810',
          },
        },
      }}
    >
      <App />
    </ConfigProvider>
  );
};

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      <I18nProvider>
        <ThemedApp />
      </I18nProvider>
    </QueryClientProvider>
  </React.StrictMode>
);
