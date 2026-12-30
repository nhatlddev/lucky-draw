import React, { useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Col,
  Form,
  Input,
  InputNumber,
  Radio,
  Row,
  Select,
  Space,
  Steps,
  Switch,
  Typography,
} from 'antd';
import {
  ApiOutlined,
  ArrowLeftOutlined,
  ArrowRightOutlined,
  DatabaseOutlined,
  LockOutlined,
  UserOutlined,
} from '@ant-design/icons';
import { api } from '../api';
import { LanguageSelect, useI18n } from '../i18n';
import type { DatabaseBackend, DatabaseChoiceInput, DatabaseInfo } from '../types';

interface AuthPageProps {
  mode: 'setup' | 'login';
  database?: DatabaseInfo;
  onSuccess: () => void;
}

interface DbFormValues {
  path?: string;
  host?: string;
  port?: number;
  database?: string;
  username?: string;
  password?: string;
  sslmode?: 'prefer' | 'require' | 'disable';
  encrypt?: 'required' | 'not_supported' | 'off';
  trust_cert?: boolean;
}

export const AuthPage: React.FC<AuthPageProps> = ({ mode, database, onSuccess }) => {
  const { t } = useI18n();
  const [step, setStep] = useState(0);
  const [backend, setBackend] = useState<DatabaseBackend>(database?.backend ?? 'sqlite');
  const [selectedDesc, setSelectedDesc] = useState<string>(database?.describe ?? '');
  const [alreadySetup, setAlreadySetup] = useState(false);
  const [notice, setNotice] = useState<{ type: 'success' | 'error'; message: string; description?: string } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [testing, setTesting] = useState(false);
  const [error, setError] = useState('');
  const [dbForm] = Form.useForm<DbFormValues>();

  const locked = database?.locked ?? false;

  const selectBackend = (next: DatabaseBackend) => {
    if (locked || next === backend) {
      return;
    }

    const currentPort = dbForm.getFieldValue('port');
    setBackend(next);
    setNotice(null);
    setAlreadySetup(false);
    if (next === 'postgres' && (!currentPort || currentPort === 1433)) {
      dbForm.setFieldValue('port', 5432);
    } else if (next === 'mssql' && (!currentPort || currentPort === 5432)) {
      dbForm.setFieldValue('port', 1433);
    }
  };

  const buildDbInput = (v: DbFormValues): DatabaseChoiceInput => {
    if (backend === 'sqlite') {
      return { backend: 'sqlite', path: v.path?.trim() || undefined };
    }

    if (backend === 'postgres') {
      return {
        backend: 'postgres',
        host: v.host?.trim(),
        port: v.port || 5432,
        database: v.database?.trim(),
        username: v.username?.trim(),
        password: v.password ?? '',
        sslmode: v.sslmode ?? 'prefer',
      };
    }

    return {
      backend: 'mssql',
      host: v.host?.trim(),
      port: v.port || 1433,
      database: v.database?.trim(),
      username: v.username?.trim(),
      password: v.password ?? '',
      encrypt: v.encrypt ?? 'required',
      trust_cert: v.trust_cert ?? true,
    };
  };

  const handleTestDb = async () => {
    const values = await dbForm.validateFields().catch(() => null);
    if (!values) {
      return;
    }

    setNotice(null);
    setAlreadySetup(false);
    setTesting(true);
    try {
      const res = await api.testDatabase(buildDbInput(values));
      setNotice({ type: 'success', message: t('connectOk'), description: res.describe });
    } catch (err) {
      setNotice({
        type: 'error',
        message: t('connectFail'),
        description: err instanceof Error ? err.message : t('connectFailDesc'),
      });
    } finally {
      setTesting(false);
    }
  };

  const handleNextDb = async () => {
    if (locked) {
      setStep(1);
      return;
    }

    const values = await dbForm.validateFields().catch(() => null);
    if (!values) {
      return;
    }

    setNotice(null);
    setAlreadySetup(false);
    setSubmitting(true);
    try {
      const res = await api.selectDatabase(buildDbInput(values));
      dbForm.setFieldValue('password', '');
      setSelectedDesc(res.describe);
      if (!res.needs_setup) {
        setAlreadySetup(true);
        return;
      }

      setStep(1);
    } catch (err) {
      setNotice({
        type: 'error',
        message: err instanceof Error ? err.message : t('saveDbFail'),
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleFinishAuth = async (values: { username: string; password: string }) => {
    setError('');
    setSubmitting(true);
    try {
      if (mode === 'setup') {
        await api.setup(values.username, values.password);
      } else {
        await api.login(values.username, values.password);
      }

      onSuccess();
    } catch (err) {
      setError(err instanceof Error ? err.message : t('genericError'));
    } finally {
      setSubmitting(false);
    }
  };

  const isSetup = mode === 'setup';

  return (
    <div className="ld-auth-wrap">
      <Card
        className={`ld-card ${isSetup ? 'ld-setup-card' : 'ld-auth-card'}`}
        styles={{ body: { padding: 0 } }}
      >
        <div className="ld-auth-body">
        <div style={{ display: 'flex', justifyContent: 'flex-end', marginBottom: 4 }}>
          <LanguageSelect />
        </div>

        <div style={{ textAlign: 'center', marginBottom: 20 }}>
          <div className="ld-brand-mark" style={{ margin: '0 auto 12px', width: 52, height: 52, fontSize: 24 }}>
            福
          </div>
          <Typography.Title level={3} style={{ margin: 0, color: '#c01e26' }}>
            {isSetup ? t('setupTitle') : t('appTitle')}
          </Typography.Title>
          <Typography.Text type="secondary">
            {isSetup ? t('setupSubtitle') : t('loginSubtitle')}
          </Typography.Text>
        </div>

        {isSetup && (
          <Steps
            current={step}
            size="small"
            style={{ marginBottom: 24 }}
            items={[
              { title: t('stepDatabase') },
              { title: t('stepAdminAccount') },
            ]}
          />
        )}

        {isSetup && step === 0 && (
          <Space direction="vertical" size={14} style={{ width: '100%' }}>
            {locked && (
              <Alert
                type="info"
                showIcon
                message={t('envLockedDb', { backend: database?.backend.toUpperCase() ?? '' })}
                description={database?.describe}
              />
            )}

            <Row gutter={[12, 12]}>
              <Col xs={24} md={8}>
                <div
                  className={`ld-db-option ${backend === 'sqlite' ? 'ld-db-option-active' : ''}`}
                  onClick={() => selectBackend('sqlite')}
                >
                  <Radio checked={backend === 'sqlite'} disabled={locked}>
                    <Typography.Text strong><DatabaseOutlined /> {t('sqliteDefault')}</Typography.Text>
                  </Radio>
                  <div style={{ fontSize: 12, color: '#6e594d', margin: '4px 0 0 24px' }}>
                    {t('sqliteDesc')}
                  </div>
                </div>
              </Col>
              <Col xs={24} md={8}>
                <div
                  className={`ld-db-option ${backend === 'postgres' ? 'ld-db-option-active' : ''}`}
                  onClick={() => selectBackend('postgres')}
                >
                  <Radio checked={backend === 'postgres'} disabled={locked}>
                    <Typography.Text strong><DatabaseOutlined /> PostgreSQL</Typography.Text>
                  </Radio>
                  <div style={{ fontSize: 12, color: '#6e594d', margin: '4px 0 0 24px' }}>
                    {t('pgDesc')}
                  </div>
                </div>
              </Col>
              <Col xs={24} md={8}>
                <div
                  className={`ld-db-option ${backend === 'mssql' ? 'ld-db-option-active' : ''}`}
                  onClick={() => selectBackend('mssql')}
                >
                  <Radio checked={backend === 'mssql'} disabled={locked}>
                    <Typography.Text strong><DatabaseOutlined /> MSSQL Server</Typography.Text>
                  </Radio>
                  <div style={{ fontSize: 12, color: '#6e594d', margin: '4px 0 0 24px' }}>
                    {t('mssqlDesc')}
                  </div>
                </div>
              </Col>
            </Row>

            <Form
              form={dbForm}
              layout="vertical"
              initialValues={{
                path: 'data/lucky-draw.db',
                port: backend === 'postgres' ? 5432 : 1433,
                sslmode: 'prefer',
                encrypt: 'required',
                trust_cert: true,
              }}
            >
              {backend === 'sqlite' ? (
                <Form.Item label={t('sqlitePathLabel')} name="path">
                  <Input disabled={locked} placeholder="data/lucky-draw.db" />
                </Form.Item>
              ) : (
                <>
                  <Row gutter={12}>
                    <Col xs={24} sm={16}>
                      <Form.Item
                        label={backend === 'postgres' ? t('pgHostLabel') : t('mssqlHostLabel')}
                        name="host"
                        rules={[{ required: true, message: t('hostRequired') }]}
                      >
                        <Input disabled={locked} placeholder="127.0.0.1" />
                      </Form.Item>
                    </Col>
                    <Col xs={24} sm={8}>
                      <Form.Item label={t('portLabel')} name="port" rules={[{ required: true, message: t('portRequired') }]}>
                        <InputNumber disabled={locked} min={1} max={65535} style={{ width: '100%' }} />
                      </Form.Item>
                    </Col>
                  </Row>
                  <Form.Item
                    label={t('dbNameLabel')}
                    name="database"
                    rules={[{ required: true, message: t('dbNameRequired') }]}
                  >
                    <Input
                      disabled={locked}
                      placeholder={backend === 'postgres' ? 'lucky_draw' : 'LuckyDrawDB'}
                    />
                  </Form.Item>
                  <Row gutter={12}>
                    <Col xs={24} sm={12}>
                      <Form.Item
                        label={t('usernameLabel')}
                        name="username"
                        rules={[{ required: true, message: t('usernameRequired') }]}
                      >
                        <Input
                          disabled={locked}
                          placeholder={backend === 'postgres' ? 'postgres' : 'sa'}
                        />
                      </Form.Item>
                    </Col>
                    <Col xs={24} sm={12}>
                      <Form.Item label={t('passwordLabel')} name="password">
                        <Input.Password disabled={locked} placeholder="••••••" />
                      </Form.Item>
                    </Col>
                  </Row>
                  {backend === 'postgres' ? (
                    <Form.Item label={t('sslmodeLabel')} name="sslmode">
                      <Select
                        disabled={locked}
                        options={[
                          { value: 'prefer', label: t('sslPrefer') },
                          { value: 'require', label: t('sslRequire') },
                          { value: 'disable', label: t('sslDisable') },
                        ]}
                      />
                    </Form.Item>
                  ) : (
                    <Row gutter={12} align="middle">
                      <Col xs={24} sm={12}>
                        <Form.Item label={t('encryptLabel')} name="encrypt">
                          <Select
                            disabled={locked}
                            options={[
                              { value: 'required', label: t('encryptRequired') },
                              { value: 'not_supported', label: t('encryptNotSupported') },
                              { value: 'off', label: t('encryptOff') },
                            ]}
                          />
                        </Form.Item>
                      </Col>
                      <Col xs={24} sm={12}>
                        <Form.Item label={t('trustCertLabel')} name="trust_cert" valuePropName="checked">
                          <Switch disabled={locked} />
                        </Form.Item>
                      </Col>
                    </Row>
                  )}
                </>
              )}
            </Form>

            {notice && (
              <Alert type={notice.type} showIcon message={notice.message} description={notice.description} />
            )}

            {alreadySetup && (
              <Alert
                type="success"
                showIcon
                message={t('dbAlreadySetup')}
                description={t('dbAlreadySetupDesc')}
                action={
                  <Button size="small" type="primary" onClick={() => onSuccess()}>
                    {t('goToLogin')}
                  </Button>
                }
              />
            )}

            <div className="ld-db-actions">
              <Button
                icon={<ApiOutlined />}
                disabled={locked || submitting}
                loading={testing}
                onClick={() => void handleTestDb()}
              >
                {t('testConnect')}
              </Button>
              <Button
                type="primary"
                icon={<ArrowRightOutlined />}
                disabled={testing}
                loading={submitting}
                onClick={() => void handleNextDb()}
              >
                {t('continueBtn')}
              </Button>
            </div>
          </Space>
        )}

        {(!isSetup || step === 1) && (
          <>
            {isSetup && selectedDesc && (
              <Alert
                type="info"
                showIcon
                style={{ marginBottom: 16 }}
                message={`Database: ${selectedDesc}`}
              />
            )}
            {error && <Alert type="error" message={error} showIcon style={{ marginBottom: 16 }} />}

            <Form layout="vertical" onFinish={handleFinishAuth} autoComplete="off">
              <Form.Item
                label={t('loginUsernameLabel')}
                name="username"
                rules={[{ required: true, message: t('loginUsernameRequired') }, { min: 3, message: t('minChars', { n: 3 }) }]}
              >
                <Input size="large" prefix={<UserOutlined />} placeholder="admin" />
              </Form.Item>
              <Form.Item
                label={t('loginPasswordLabel')}
                name="password"
                rules={[{ required: true, message: t('loginPasswordRequired') }, { min: 6, message: t('minChars', { n: 6 }) }]}
              >
                <Input.Password size="large" prefix={<LockOutlined />} placeholder="••••••" />
              </Form.Item>
              <Space style={{ width: '100%' }} direction="vertical" size={8}>
                <Button type="primary" htmlType="submit" size="large" block loading={submitting}>
                  {isSetup ? t('createAndStart') : t('loginBtn')}
                </Button>
                {isSetup && (
                  <Button block icon={<ArrowLeftOutlined />} onClick={() => setStep(0)}>
                    {t('backToDb')}
                  </Button>
                )}
              </Space>
            </Form>
          </>
        )}

        <hr className="ld-gold-rule" style={{ margin: '24px 0 16px' }} />
        <Space wrap style={{ width: '100%', justifyContent: 'center' }}>
          <Button type="link" size="small" href="/stage" target="_blank" rel="noopener noreferrer">{t('stageScreenLink')}</Button>
          <Button type="link" size="small" href="/mc" target="_blank" rel="noopener noreferrer">{t('mcRemoteLink')}</Button>
          <Button type="link" size="small" href="/lookup" target="_blank" rel="noopener noreferrer">{t('lookupOddsLink')}</Button>
        </Space>
        </div>
      </Card>
    </div>
  );
};
