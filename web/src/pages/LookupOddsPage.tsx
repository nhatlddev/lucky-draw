import React, { useEffect, useState } from 'react';
import { Alert, Button, Card, Col, Input, Row, Skeleton, Space, Tag, Typography } from 'antd';
import { SearchOutlined, TrophyOutlined } from '@ant-design/icons';
import { api, formatTicketNumbers } from '../api';
import { getSessionStatusMeta, LanguageSelect, useI18n } from '../i18n';
import type { LookupResult, PublicSession } from '../types';

interface LookupOddsPageProps {
  initialSessionKey: string | null;
  onNavigate: (path: string) => void;
}

export const LookupOddsPage: React.FC<LookupOddsPageProps> = ({ initialSessionKey, onNavigate }) => {
  const { locale, t } = useI18n();
  const statusMeta = getSessionStatusMeta(locale);
  const [session, setSession] = useState<PublicSession | null>(null);
  const [sessionLoading, setSessionLoading] = useState(true);
  const [code, setCode] = useState('');
  const [result, setResult] = useState<LookupResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');

  useEffect(() => {
    let active = true;
    setSessionLoading(true);
    setResult(null);
    setError('');

    const load = async () => {
      try {
        if (initialSessionKey) {
          const single = await api.publicSession(initialSessionKey);
          if (active) {
            setSession(single);
          }
        } else {
          const list = await api.publicSessions();
          const preferred = list.find((s) => s.status === 'RUNNING' || s.status === 'LOCKED') ?? list[0] ?? null;
          if (active) {
            setSession(preferred);
          }
        }
      } catch (err) {
        if (active) {
          setSession(null);
          setError(err instanceof Error ? err.message : t('loadSessionFail'));
        }
      } finally {
        if (active) {
          setSessionLoading(false);
        }
      }
    };

    void load();
    return () => {
      active = false;
    };
  }, [initialSessionKey, t]);

  const handleLookup = async () => {
    if (!session || !code.trim()) {
      return;
    }

    setLoading(true);
    setError('');
    try {
      setResult(await api.publicLookup(session.public_id, code.trim()));
    } catch (err) {
      setError(err instanceof Error ? err.message : t('lookupFail'));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div>
      <header className="ld-topbar">
        <div className="ld-brand" onClick={() => onNavigate('/')}>
          <span className="ld-brand-mark">福</span>
          <span>{t('lookupTopTitle')}</span>
        </div>
        <Space>
          <LanguageSelect />
          <Button
            type="text"
            href={session ? `/stage/${session.public_id}` : '/stage'}
            target="_blank"
            rel="noopener noreferrer"
          >
            {t('stage')}
          </Button>
          <Button type="text" onClick={() => onNavigate('/login')}>{t('admin')}</Button>
        </Space>
      </header>

      <main style={{ maxWidth: 680, margin: '0 auto', padding: '20px 12px 40px' }}>
        <Card className="ld-card" styles={{ body: { padding: 0 } }}>
          <div className="ld-card-pad">
          <Typography.Title level={3} style={{ marginTop: 0, color: '#c01e26' }}>
            {t('lookupHeading')}
          </Typography.Title>
          <Typography.Text type="secondary" style={{ display: 'block', marginBottom: 14 }}>
            {t('lookupSubheading')}
          </Typography.Text>

          {sessionLoading ? (
            <Skeleton active paragraph={{ rows: 1 }} title={false} style={{ marginBottom: 14 }} />
          ) : session ? (
            <div className="ld-lookup-session-strip">
              <div style={{ minWidth: 0 }}>
                <div style={{ fontSize: 12, color: '#6e594d', fontWeight: 500 }}>{session.branch_name}</div>
                <div style={{ fontSize: 15, fontWeight: 700, color: '#2c1810', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {session.name}
                </div>
              </div>
              <Tag color={(statusMeta[session.status] ?? { color: 'default' }).color} style={{ marginInlineEnd: 0, flexShrink: 0 }}>
                {(statusMeta[session.status] ?? { label: session.status }).label}
              </Tag>
            </div>
          ) : (
            <Alert type="info" showIcon message={t('lookupNoSession')} style={{ marginBottom: 14 }} />
          )}

          <div className="ld-lookup-search">
            <Input
              size="large"
              className="ld-mono"
              prefix={<SearchOutlined />}
              placeholder={t('lookupCodePlaceholder')}
              value={code}
              disabled={!session}
              onChange={(e) => setCode(e.target.value)}
              onPressEnter={() => void handleLookup()}
            />
            <Button
              type="primary"
              size="large"
              disabled={!session || !code.trim()}
              loading={loading}
              onClick={() => void handleLookup()}
            >
              {t('lookupBtn')}
            </Button>
          </div>

          {error && <Alert type="error" message={error} showIcon style={{ marginTop: 16 }} />}

          {result && (
            <div style={{ marginTop: 22 }}>
              <hr className="ld-gold-rule" style={{ marginBottom: 18 }} />
              {!result.found || !result.participant ? (
                <Alert
                  type="info"
                  showIcon
                  message={t('lookupNotFound')}
                  description={t('lookupNotFoundDesc', {
                    branch: result.session.branch_name,
                    count: result.remaining_participants,
                  })}
                />
              ) : (
                <Space direction="vertical" size={14} style={{ width: '100%' }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
                    <div>
                      <div style={{ fontSize: 18, fontWeight: 700 }}>
                        {result.participant.full_name || result.participant.employee_code}
                      </div>
                      <div style={{ fontSize: 13, color: '#6e594d' }}>
                        {result.participant.chinese_name ? `${result.participant.chinese_name} · ` : ''}
                        {result.participant.department_name || '—'}
                      </div>
                    </div>
                    <Tag color={(statusMeta[result.session.status] ?? { color: 'default' }).color}>
                      {(statusMeta[result.session.status] ?? { label: result.session.status }).label}
                    </Tag>
                  </div>

                  {result.participant.status === 'WON' ? (
                    <div
                      style={{
                        borderRadius: 16,
                        border: '1px solid #cc9326',
                        background: 'linear-gradient(135deg, #fff8e8, #fdecc4)',
                        padding: 24,
                        textAlign: 'center',
                      }}
                    >
                      <TrophyOutlined style={{ fontSize: 32, color: '#cc9326' }} />
                      <div style={{ fontSize: 16, fontWeight: 700, color: '#c01e26', marginTop: 6 }}>
                        {t('lookupWonTitle')}
                      </div>
                      <div className="ld-mono" style={{ fontSize: 28, fontWeight: 800, color: '#c01e26', marginTop: 4 }}>
                        {t('lookupTicketNo', { no: result.participant.won_ticket_no ?? '' })}
                      </div>
                      <div style={{ fontSize: 13, color: '#6e594d' }}>
                        {t('lookupRoundNo', { no: result.participant.won_round_no ?? '' })}
                      </div>
                    </div>
                  ) : (
                    <div
                      style={{
                        borderRadius: 16,
                        background: 'linear-gradient(135deg, #c01e26, #8c131a)',
                        color: '#fff8ed',
                        padding: 24,
                        textAlign: 'center',
                      }}
                    >
                      <div style={{ fontSize: 12, letterSpacing: '0.18em', textTransform: 'uppercase', color: '#f5d68a' }}>
                        {t('lookupOddsHeading')}
                      </div>
                      <div style={{ fontSize: 'clamp(34px, 10vw, 48px)', fontWeight: 800, lineHeight: 1.15, marginTop: 4 }}>
                        {result.win_probability_percent}%
                      </div>
                      <div style={{ fontSize: 13, color: 'rgba(255,248,237,0.86)', marginTop: 4 }}>
                        {t('lookupOddsSub', { mine: result.participant.ticket_count, total: result.remaining_tickets })}
                      </div>
                    </div>
                  )}

                  {result.session.exclude_maternity_remote &&
                    result.participant.status === 'ELIGIBLE' &&
                    (result.participant.is_maternity_leave || result.participant.is_remote) && (
                      <Alert
                        type="info"
                        showIcon
                        message={t('lookupPausedInParty')}
                      />
                    )}

                  <Row gutter={[10, 10]}>
                    <Col xs={12} sm={6}>
                      <div className="ld-stat-tile">
                        <div className="ld-stat-label">{t('colCode')}</div>
                        <div className="ld-mono" style={{ fontWeight: 700 }}>{result.participant.employee_code}</div>
                      </div>
                    </Col>
                    <Col xs={12} sm={6}>
                      <div className="ld-stat-tile">
                        <div className="ld-stat-label">{t('colDept')}</div>
                        <div style={{ fontWeight: 700, wordBreak: 'break-word' }}>{result.participant.department_name || '—'}</div>
                      </div>
                    </Col>
                    <Col xs={12} sm={6}>
                      <div className="ld-stat-tile">
                        <div className="ld-stat-label">{t('colTickets')}</div>
                        <div style={{ fontWeight: 700 }}>
                          {result.participant.ticket_count} {t('ticketsUnit')}
                        </div>
                      </div>
                    </Col>
                    <Col xs={12} sm={6}>
                      <div className="ld-stat-tile">
                        <div className="ld-stat-label">{t('lookupRange')}</div>
                        <div className="ld-mono" style={{ fontWeight: 700, color: '#c01e26', wordBreak: 'break-word' }}>
                          {formatTicketNumbers(result.participant.ticket_numbers, result.participant.ticket_count)}
                        </div>
                      </div>
                    </Col>
                  </Row>
                </Space>
              )}
            </div>
          )}
          </div>
        </Card>
      </main>
    </div>
  );
};
