import React, { useCallback, useEffect, useState } from 'react';
import { Alert, Button, Card, Input, Modal, Popconfirm, Segmented, Select, Space, Tag, Typography } from 'antd';
import {
  KeyOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  StopOutlined,
  UserDeleteOutlined,
} from '@ant-design/icons';
import { api, generateClientSeed } from '../api';
import { LanguageSelect, useI18n } from '../i18n';
import type { PublicSession, RoundDto, StageState } from '../types';

const SPIN_SECS_KEY = 'ld_spin_secs';
const SPIN_OPTIONS = [3, 5, 8, 10] as const;

function readInitialSpinSecs(): number {
  try {
    const raw = Number(localStorage.getItem(SPIN_SECS_KEY));
    if (SPIN_OPTIONS.includes(raw as (typeof SPIN_OPTIONS)[number])) {
      return raw;
    }
  } catch {
    // ignore storage errors
  }

  return 5;
}

interface McRemotePageProps {
  initialSessionId: number | null;
  isAdmin: boolean;
  onNavigate: (path: string) => void;
}

export const McRemotePage: React.FC<McRemotePageProps> = ({ initialSessionId, isAdmin, onNavigate }) => {
  const { t } = useI18n();
  const [sessions, setSessions] = useState<PublicSession[]>([]);
  const [sessionId, setSessionId] = useState<number | null>(initialSessionId);
  const [pin, setPin] = useState<string>(() => {
    if (!initialSessionId) {
      return '';
    }

    return sessionStorage.getItem(`ld_pin_${initialSessionId}`) ?? '';
  });
  const [pinInput, setPinInput] = useState(pin);
  const [authorized, setAuthorized] = useState(isAdmin);
  const [state, setState] = useState<StageState | null>(null);
  const [sseLive, setSseLive] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [spinSecs, setSpinSecs] = useState<number>(readInitialSpinSecs);
  const [spinEndAt, setSpinEndAt] = useState<number | null>(null);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());
  const [confirmStartOpen, setConfirmStartOpen] = useState(false);

  useEffect(() => {
    setAuthorized(isAdmin || !!pin);
  }, [isAdmin, pin]);

  useEffect(() => {
    api.publicSessions().then((list) => {
      setSessions(list);
      if (!sessionId && list.length > 0) {
        const preferred = list.find((s) => s.status === 'RUNNING' || s.status === 'LOCKED') ?? list[0];
        setSessionId(preferred.id);
        const savedPin = sessionStorage.getItem(`ld_pin_${preferred.id}`) ?? '';
        setPin(savedPin);
        setPinInput(savedPin);
      }
    }).catch((err) => setError(err instanceof Error ? err.message : t('loadSessionFail')));
  }, [sessionId, t]);

  const syncState = useCallback(async () => {
    if (!sessionId || (!isAdmin && !pin)) {
      return;
    }

    try {
      const st = await api.mcState(sessionId, isAdmin ? undefined : pin);
      setState(st);
      setAuthorized(true);
      setError('');
      if (st.active_round?.status !== 'SPINNING') {
        setSpinEndAt(null);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : t('connError');
      setError(msg);
      if (msg.toLowerCase().includes('pin')) {
        setAuthorized(false);
      }
    }
  }, [sessionId, isAdmin, pin, t]);

  useEffect(() => {
    void syncState();
  }, [syncState]);

  useEffect(() => {
    if (!sessionId) {
      return;
    }

    const es = new EventSource(`/api/v1/public/sessions/${sessionId}/events`);
    es.onopen = () => setSseLive(true);
    es.onerror = () => setSseLive(false);
    es.addEventListener('stage', () => {
      void syncState();
    });
    return () => {
      es.close();
      setSseLive(false);
    };
  }, [sessionId, syncState]);

  const isSpinning = state?.active_round?.status === 'SPINNING';

  useEffect(() => {
    if (!isSpinning) {
      return;
    }

    setNowMs(Date.now());
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 200);
    return () => {
      window.clearInterval(timer);
    };
  }, [isSpinning]);

  const handleChangeSpinSecs = (value: number) => {
    setSpinSecs(value);
    try {
      localStorage.setItem(SPIN_SECS_KEY, String(value));
    } catch {
      // ignore storage errors
    }
  };

  const handleSelectSession = (id: number) => {
    setSessionId(id);
    const saved = sessionStorage.getItem(`ld_pin_${id}`) ?? '';
    setPin(saved);
    setPinInput(saved);
    setState(null);
    setSpinEndAt(null);
    setAuthorized(isAdmin || !!saved);
    setError('');
  };

  const handleUnlockPin = async () => {
    if (!sessionId || !pinInput.trim()) {
      return;
    }

    setBusy(true);
    setError('');
    try {
      await api.mcVerifyPin(sessionId, pinInput.trim());
      sessionStorage.setItem(`ld_pin_${sessionId}`, pinInput.trim());
      setPin(pinInput.trim());
      setAuthorized(true);
    } catch (err) {
      setError(err instanceof Error ? err.message : t('invalidPin'));
    } finally {
      setBusy(false);
    }
  };

  const runAction = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    setError('');
    try {
      await fn();
      await syncState();
    } catch (err) {
      setError(err instanceof Error ? err.message : t('actionFail'));
    } finally {
      setBusy(false);
    }
  };

  const round: RoundDto | null = state?.active_round ?? null;
  const effectivePin = isAdmin ? undefined : pin;
  const remainingSec = spinEndAt !== null ? Math.max(0, Math.ceil((spinEndAt - nowMs) / 1000)) : 0;
  const showForceReveal = isSpinning && (spinEndAt === null || nowMs - spinEndAt > 2000);

  const handleStartOneTap = () => {
    if (!state) {
      return;
    }

    void runAction(async () => {
      const targetRoundNo =
        round && round.status === 'COMMITTED'
          ? round.round_no
          : (await api.mcCommit(state.session.id, effectivePin)).round_no;
      await api.mcStart(state.session.id, targetRoundNo, effectivePin, spinSecs * 1000);
      const endAt = Date.now() + spinSecs * 1000;
      setNowMs(Date.now());
      setSpinEndAt(endAt);
    });
  };

  return (
    <div>
      <header className="ld-topbar">
        <div className="ld-brand" style={{ minWidth: 0 }} onClick={() => onNavigate('/')}>
          <span className="ld-brand-mark" style={{ flexShrink: 0 }}>福</span>
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{t('mcTitle')}</span>
        </div>
        <Space wrap size="small">
          <LanguageSelect />
          <Tag color={sseLive ? 'green' : 'gold'} style={{ marginInlineEnd: 0 }}>
            {sseLive ? 'LED LIVE' : 'SYNC'}
          </Tag>
        </Space>
      </header>

      <main className="ld-mc-wrap">
        <Space direction="vertical" size={14} style={{ width: '100%' }}>
          <Card className="ld-card" size="small">
            <div style={{ fontSize: 12, color: '#6e594d', marginBottom: 6 }}>{t('selectSessionLabel')}</div>
            <div style={{ display: 'flex', gap: 8 }}>
              <Select
                style={{ flex: 1 }}
                value={sessionId ?? undefined}
                onChange={handleSelectSession}
                placeholder={t('selectSessionLabel')}
                options={sessions.map((s) => ({
                  value: s.id,
                  label: `${s.name} (${s.branch_name} - ${s.status})`,
                }))}
              />
              <Button icon={<ReloadOutlined />} onClick={() => void syncState()} />
            </div>
          </Card>

          {error && <Alert type="error" message={error} closable onClose={() => setError('')} showIcon />}

          {!authorized && sessionId && (
            <Card className="ld-card" styles={{ body: { padding: 24, textAlign: 'center' } }}>
              <KeyOutlined style={{ fontSize: 28, color: '#cc9326', marginBottom: 8 }} />
              <Typography.Title level={5} style={{ marginTop: 0 }}>{t('enterPinTitle')}</Typography.Title>
              <Typography.Text type="secondary" style={{ display: 'block', marginBottom: 14 }}>
                {t('enterPinDesc')}
              </Typography.Text>
              <Input
                size="large"
                maxLength={6}
                className="ld-mono"
                style={{ textAlign: 'center', fontSize: 24, letterSpacing: 6, marginBottom: 14 }}
                placeholder="000000"
                value={pinInput}
                onChange={(e) => setPinInput(e.target.value)}
                onPressEnter={() => void handleUnlockPin()}
              />
              <Button type="primary" size="large" block loading={busy} onClick={() => void handleUnlockPin()}>
                {t('unlockBtn')}
              </Button>
            </Card>
          )}

          {authorized && state && (
            <>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                <div className="ld-stat-tile" style={{ textAlign: 'center' }}>
                  <div className="ld-stat-label">{t('remainingLabel')}</div>
                  <div className="ld-stat-value">{state.remaining_participants} {t('employeeUnit')}</div>
                </div>
                <div className="ld-stat-tile" style={{ textAlign: 'center' }}>
                  <div className="ld-stat-label">{t('ticketsLeftLabel')}</div>
                  <div className="ld-stat-value" style={{ color: '#c01e26' }}>{state.remaining_tickets}</div>
                </div>
              </div>

              {state.session.status === 'DRAFT' && (
                <Alert
                  type="warning"
                  showIcon
                  message={t('draftAlertTitle')}
                  description={t('draftAlertDesc')}
                />
              )}

              {state.session.status === 'FINISHED' && (
                <Alert
                  type="success"
                  showIcon
                  message={t('finishedAlertTitle')}
                  description={t('finishedAlertDesc', { count: state.winners.length })}
                />
              )}

              {(state.session.status === 'LOCKED' || state.session.status === 'RUNNING') && (
                <>
                  {(!round || round.status !== 'SPINNING') && (
                    <>
                      {round && round.status === 'WON' && (
                        <div className="ld-card" style={{ padding: 20, textAlign: 'center', borderColor: '#cc9326' }}>
                          <div style={{ fontSize: 12, color: '#cc9326', fontWeight: 700, textTransform: 'uppercase' }}>
                            {t('winnerRoundLabel', { round: round.round_no })}
                          </div>
                          <div className="ld-mono" style={{ fontSize: 30, fontWeight: 800, color: '#c01e26', marginTop: 4 }}>
                            #{round.winning_ticket_no}
                          </div>
                          <div style={{ fontSize: 22, fontWeight: 700 }}>{round.winner_full_name || round.winner_employee_code}</div>
                          {round.winner_chinese_name && (
                            <div style={{ fontSize: 17, color: '#6e594d' }}>{round.winner_chinese_name}</div>
                          )}
                          <div style={{ fontSize: 13, color: '#6e594d', marginTop: 6 }}>
                            {t('colCode')}: <b className="ld-mono">{round.winner_employee_code}</b> · {round.winner_department_name || '—'}
                          </div>
                          {round.winner_is_business_trip && (
                            <div style={{ marginTop: 10 }}>
                              <Tag color="cyan" style={{ fontSize: 13, fontWeight: 700, padding: '2px 12px', marginInlineEnd: 0 }}>
                                {t('mcBusinessTripTag')}
                              </Tag>
                            </div>
                          )}
                        </div>
                      )}

                      {round && round.status === 'VOIDED_ABSENT' && (
                        <Alert
                          type="info"
                          showIcon
                          message={t('voidedAlert', {
                            round: round.round_no,
                            name: round.winner_full_name || round.winner_employee_code || '',
                          })}
                        />
                      )}

                      <div className="ld-card" style={{ padding: '12px 14px', display: 'flex', flexDirection: 'column', gap: 8 }}>
                        <span style={{ fontSize: 13, fontWeight: 600, color: '#6e594d' }}>
                          {t('spinDurationLabel')}
                        </span>
                        <Segmented
                          block
                          value={spinSecs}
                          onChange={(v) => handleChangeSpinSecs(Number(v))}
                          options={SPIN_OPTIONS.map((sec) => ({
                            value: sec,
                            label: t('secondsUnit', { n: sec }),
                          }))}
                        />
                      </div>

                      <Button
                        type="primary"
                        block
                        className="ld-mc-btn"
                        style={{ background: '#2b7a40', borderColor: '#2b7a40' }}
                        icon={<PlayCircleOutlined />}
                        disabled={busy || state.remaining_tickets <= 0}
                        loading={busy}
                        onClick={() => setConfirmStartOpen(true)}
                      >
                        {state.remaining_tickets <= 0 ? t('noTicketsLeft') : t('startDrawBtn')}
                      </Button>

                      {round && round.status === 'WON' && (
                        round.winner_is_business_trip ? (
                          <div>
                            <Button danger block size="large" icon={<UserDeleteOutlined />} disabled>
                              {t('voidAbsentBtn')}
                            </Button>
                            <div style={{ fontSize: 12, color: '#0e7490', textAlign: 'center', marginTop: 6, fontWeight: 600 }}>
                              {t('mcBusinessTripCannotVoid')}
                            </div>
                          </div>
                        ) : (
                          <Popconfirm
                            title={t('voidAbsentTitle')}
                            description={t('voidAbsentDesc')}
                            okText={t('voidAbsentOk')}
                            cancelText={t('close')}
                            onConfirm={() =>
                              void runAction(() =>
                                api.mcVoidAbsent(state.session.id, round.round_no, t('absentReason'), effectivePin)
                              )
                            }
                          >
                            <Button danger block size="large" icon={<UserDeleteOutlined />} disabled={busy}>
                              {t('voidAbsentBtn')}
                            </Button>
                          </Popconfirm>
                        )
                      )}
                    </>
                  )}

                  {round && round.status === 'SPINNING' && (
                    <>
                      <div
                        className="ld-card"
                        style={{
                          padding: 24,
                          textAlign: 'center',
                          borderColor: '#c01e26',
                          background: '#fef1f0',
                        }}
                      >
                        <div style={{ fontSize: 15, fontWeight: 700, color: '#c01e26' }}>
                          {remainingSec > 0
                            ? t('spinningCountdown', { round: round.round_no, sec: remainingSec })
                            : t('spinningRevealing', { round: round.round_no })}
                        </div>
                        {remainingSec > 0 && (
                          <div className="ld-mono" style={{ fontSize: 44, fontWeight: 800, color: '#c01e26', marginTop: 8 }}>
                            {remainingSec}s
                          </div>
                        )}
                      </div>

                      {showForceReveal && (
                        <Button
                          block
                          size="large"
                          icon={<StopOutlined />}
                          loading={busy}
                          onClick={() =>
                            void runAction(async () => {
                              await api.mcStop(state.session.id, round.round_no, generateClientSeed(), effectivePin);
                            })
                          }
                        >
                          {t('forceRevealBtn')}
                        </Button>
                      )}
                    </>
                  )}
                </>
              )}
            </>
          )}
        </Space>
      </main>

      <Modal
        centered
        open={confirmStartOpen}
        title={t('confirmStartTitle')}
        okText={t('confirmStartOk')}
        cancelText={t('cancel')}
        confirmLoading={busy}
        okButtonProps={{ size: 'large', style: { background: '#2b7a40', borderColor: '#2b7a40' } }}
        cancelButtonProps={{ size: 'large' }}
        onOk={() => {
          setConfirmStartOpen(false);
          handleStartOneTap();
        }}
        onCancel={() => setConfirmStartOpen(false)}
      >
        <Typography.Text style={{ fontSize: 15 }}>
          {state
            ? t('confirmStartDesc', {
                sec: spinSecs,
                people: state.remaining_participants,
                tickets: state.remaining_tickets,
              })
            : ''}
        </Typography.Text>
      </Modal>
    </div>
  );
};
