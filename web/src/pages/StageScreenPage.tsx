import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Select } from 'antd';
import { FullscreenExitOutlined, FullscreenOutlined } from '@ant-design/icons';
import { api } from '../api';
import type { CandidatePreview, LiveEvent, PublicSession, RoundDto, StageState } from '../types';

interface StageScreenPageProps {
  initialSessionId: number | null;
}

export const StageScreenPage: React.FC<StageScreenPageProps> = ({ initialSessionId }) => {
  const [sessions, setSessions] = useState<PublicSession[]>([]);
  const [sessionId, setSessionId] = useState<number | null>(initialSessionId);
  const [state, setState] = useState<StageState | null>(null);
  const [sseLive, setSseLive] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);

  const [displayMode, setDisplayMode] = useState<'IDLE' | 'SPINNING' | 'WINNER'>('IDLE');
  const [slotPreview, setSlotPreview] = useState<CandidatePreview | null>(null);
  const [displayedWinner, setDisplayedWinner] = useState<RoundDto | null>(null);

  const poolRef = useRef<CandidatePreview[]>([]);
  const rafRef = useRef<number | null>(null);
  const lastFrameRef = useRef(0);
  const modeRef = useRef<'IDLE' | 'SPINNING' | 'WINNER'>('IDLE');

  useEffect(() => {
    modeRef.current = displayMode;
  }, [displayMode]);

  useEffect(() => {
    poolRef.current = state?.candidate_pool ?? [];
  }, [state]);

  const stopSlotLoop = useCallback(() => {
    if (rafRef.current !== null) {
      cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
  }, []);

  const startSlotLoop = useCallback(() => {
    if (rafRef.current !== null) {
      return;
    }

    lastFrameRef.current = 0;
    const tick = (now: number) => {
      if (now - lastFrameRef.current >= 65) {
        lastFrameRef.current = now;
        const pool = poolRef.current;
        if (pool.length > 0) {
          const idx = Math.floor(Math.random() * pool.length);
          setSlotPreview(pool[idx]);
        }
      }

      rafRef.current = requestAnimationFrame(tick);
    };
    rafRef.current = requestAnimationFrame(tick);
  }, []);

  const syncState = useCallback(async () => {
    if (!sessionId) {
      return;
    }

    try {
      const st = await api.publicStage(sessionId);
      setState(st);
      const round = st.active_round;
      if (round && round.status === 'SPINNING') {
        setDisplayMode('SPINNING');
        startSlotLoop();
      } else if (round && round.status === 'WON') {
        if (modeRef.current !== 'SPINNING') {
          setDisplayedWinner(round);
          setDisplayMode('WINNER');
        }
      } else {
        stopSlotLoop();
        setDisplayMode('IDLE');
      }
    } catch {
      // keep last known display state on transient error
    }
  }, [sessionId, startSlotLoop, stopSlotLoop]);

  useEffect(() => {
    if (initialSessionId) {
      setSessionId(initialSessionId);
      return;
    }

    api.publicSessions().then((list) => {
      setSessions(list);
      const preferred = list.find((s) => s.status === 'RUNNING' || s.status === 'LOCKED') ?? list[0];
      if (preferred) {
        setSessionId(preferred.id);
      }
    }).catch(() => undefined);
  }, [initialSessionId]);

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
    es.addEventListener('stage', (ev) => {
      try {
        const msg = JSON.parse((ev as MessageEvent).data) as LiveEvent;
        if (msg.action === 'ROUND_SPINNING') {
          setDisplayMode('SPINNING');
          startSlotLoop();
          void syncState();
          return;
        }

        if (msg.action === 'ROUND_WON' && msg.payload) {
          const winner = msg.payload as RoundDto;
          stopSlotLoop();
          setDisplayedWinner(winner);
          setDisplayMode('WINNER');
          void syncState();
          return;
        }

        stopSlotLoop();
        setDisplayMode('IDLE');
        void syncState();
      } catch {
        void syncState();
      }
    });

    const fallback = window.setInterval(() => {
      void syncState();
    }, 10000);

    return () => {
      es.close();
      window.clearInterval(fallback);
      setSseLive(false);
    };
  }, [sessionId, startSlotLoop, stopSlotLoop, syncState]);

  useEffect(() => {
    return () => {
      stopSlotLoop();
    };
  }, [stopSlotLoop]);

  const toggleFullscreen = () => {
    if (!document.fullscreenElement) {
      void document.documentElement.requestFullscreen?.();
      setIsFullscreen(true);
    } else {
      void document.exitFullscreen?.();
      setIsFullscreen(false);
    }
  };

  const round = state?.active_round ?? null;
  const winnersReversed = [...(state?.winners ?? [])].reverse();

  return (
    <div className="ld-stage">
      {/* Top header */}
      <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 12, marginBottom: 24 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 16 }}>
          <div
            style={{
              width: 48,
              height: 48,
              borderRadius: 12,
              border: '1px solid rgba(245, 214, 138, 0.65)',
              display: 'grid',
              placeItems: 'center',
              color: '#f5d68a',
              fontSize: 24,
              fontWeight: 800,
              background: 'rgba(192, 30, 38, 0.65)',
            }}
          >
            福
          </div>
          <div>
            <div style={{ fontSize: 12, letterSpacing: '0.2em', textTransform: 'uppercase', color: 'rgba(245, 214, 138, 0.9)' }}>
              {state?.session.branch_name
                ? `Quay số tất niên · 歲末尾牙抽獎 · ${state.session.branch_name}`
                : 'Quay số tất niên · 歲末尾牙抽獎'}
            </div>
            <h1 className="ld-stage-gold" style={{ margin: 0, fontSize: 'clamp(24px, 3vw, 40px)', fontWeight: 800, lineHeight: 1.15 }}>
              {state?.session.name ?? 'CHÀO MỪNG XUÂN MỚI · 歡慶新春'}
            </h1>
          </div>
          {!initialSessionId && sessions.length > 1 && (
            <Select
              value={sessionId ?? undefined}
              onChange={(v) => setSessionId(v)}
              style={{ minWidth: 180, maxWidth: '100%' }}
              options={sessions.map((s) => ({ value: s.id, label: `${s.name} (${s.branch_name})` }))}
            />
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <span
            style={{
              fontSize: 12,
              fontWeight: 600,
              padding: '4px 12px',
              borderRadius: 999,
              border: `1px solid ${sseLive ? 'rgba(132, 204, 152, 0.6)' : 'rgba(245, 214, 138, 0.5)'}`,
              color: sseLive ? '#b9f0c8' : '#f5d68a',
              background: 'rgba(0,0,0,0.2)',
            }}
          >
            {sseLive ? '● LIVE' : '○ SYNC'}
          </span>
          <Button
            ghost
            style={{ color: '#f5d68a', borderColor: 'rgba(245, 214, 138, 0.5)' }}
            icon={isFullscreen ? <FullscreenExitOutlined /> : <FullscreenOutlined />}
            onClick={toggleFullscreen}
          />
        </div>
      </div>

      {/* Main layout */}
      <div className="ld-stage-grid">
        <div className="ld-stage-main">
          <div
            key={displayMode === 'WINNER' && displayedWinner ? `winner-${displayedWinner.round_no}` : displayMode}
            className={`ld-stage-frame ${displayMode === 'WINNER' ? 'ld-stage-winner' : ''}`}
          >
            {!state ? (
              <div style={{ fontSize: 22, color: 'rgba(245, 214, 138, 0.85)', padding: '36px 0' }}>
                {sessions.length === 0 ? (
                  <>
                    <div>Chưa có phiên quay nào được mở.</div>
                    <div style={{ fontSize: 18, marginTop: 8 }}>尚無開啟的抽獎場次</div>
                  </>
                ) : (
                  <>
                    <div>Đang tải dữ liệu phiên quay...</div>
                    <div style={{ fontSize: 18, marginTop: 8 }}>正在載入抽獎資料...</div>
                  </>
                )}
              </div>
            ) : displayMode === 'SPINNING' ? (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
                <div style={{ fontSize: 14, letterSpacing: '0.24em', textTransform: 'uppercase', color: '#f5d68a' }}>
                  Đang quay lượt #{round?.round_no} · 第 {round?.round_no} 輪抽獎中
                </div>
                <div className="ld-mono ld-stage-gold" style={{ fontSize: 'clamp(44px, 6vw, 76px)', fontWeight: 900, letterSpacing: 4, minHeight: '1.15em' }}>
                  {slotPreview?.employee_code ?? '--------'}
                </div>
                <div style={{ fontSize: 'clamp(30px, 4vw, 52px)', fontWeight: 700, color: '#fff', minHeight: '1.2em' }}>
                  {slotPreview?.full_name ?? '...'}
                </div>
                <div style={{ fontSize: 'clamp(20px, 2.8vw, 34px)', color: 'rgba(255, 248, 237, 0.9)', minHeight: '1.2em' }}>
                  {slotPreview?.chinese_name ?? ''}
                </div>
                <div style={{ fontSize: 'clamp(16px, 2vw, 24px)', color: 'rgba(245, 214, 138, 0.92)' }}>
                  {slotPreview?.department_name ?? ''}
                </div>
              </div>
            ) : displayMode === 'WINNER' && displayedWinner ? (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 20, alignItems: 'center', width: '100%' }}>
                <div style={{ fontSize: 'clamp(16px, 2vw, 26px)', letterSpacing: '0.18em', textTransform: 'uppercase', color: '#f5d68a', fontWeight: 700 }}>
                  CHÚC MỪNG LƯỢT #{displayedWinner.round_no} · 恭喜第 {displayedWinner.round_no} 輪中獎
                </div>
                <div
                  style={{
                    border: '1px solid rgba(245, 214, 138, 0.78)',
                    background: 'rgba(245, 214, 138, 0.18)',
                    borderRadius: 18,
                    padding: '10px 30px',
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: 14,
                  }}
                >
                  <span style={{ fontSize: 'clamp(14px, 1.6vw, 20px)', textTransform: 'uppercase', color: 'rgba(255, 248, 237, 0.92)' }}>
                    Mã phiếu / 抽獎號碼
                  </span>
                  <span className="ld-mono ld-stage-gold" style={{ fontSize: 'clamp(34px, 4.2vw, 56px)', fontWeight: 900, lineHeight: 1 }}>
                    #{displayedWinner.winning_ticket_no}
                  </span>
                </div>
                <div
                  className="ld-stage-gold ld-winner-name-burst"
                  style={{ fontSize: 'clamp(46px, 7vw, 96px)', fontWeight: 900, lineHeight: 1.08 }}
                >
                  {displayedWinner.winner_full_name || displayedWinner.winner_employee_code}
                </div>
                {displayedWinner.winner_chinese_name && (
                  <div style={{ fontSize: 'clamp(32px, 4.8vw, 64px)', fontWeight: 700, color: '#fff8ed', lineHeight: 1.15 }}>
                    {displayedWinner.winner_chinese_name}
                  </div>
                )}
                {displayedWinner.winner_is_business_trip && (
                  <div
                    style={{
                      display: 'inline-flex',
                      alignItems: 'center',
                      gap: 10,
                      padding: '6px 22px',
                      borderRadius: 999,
                      border: '1px solid rgba(125, 211, 252, 0.85)',
                      background: 'rgba(14, 116, 144, 0.55)',
                      color: '#e0f2fe',
                      fontSize: 'clamp(16px, 2vw, 26px)',
                      fontWeight: 800,
                      letterSpacing: '0.1em',
                    }}
                  >
                    ĐANG CÔNG TÁC · 出差中
                  </div>
                )}
                <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'center', gap: '10px 32px', fontSize: 'clamp(18px, 2.6vw, 32px)', color: 'rgba(255, 248, 237, 0.94)', marginTop: 8 }}>
                  <span>MSNV / 工號: <b className="ld-mono" style={{ color: '#fff' }}>{displayedWinner.winner_employee_code}</b></span>
                  <span>Tên bộ phận / 部門名稱: <b style={{ color: '#fff' }}>{displayedWinner.winner_department_name || '—'}</b></span>
                </div>
              </div>
            ) : round && round.status === 'COMMITTED' ? (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
                <div style={{ fontSize: 15, letterSpacing: '0.24em', textTransform: 'uppercase', color: '#f5d68a' }}>
                  Lượt #{round.round_no} · 第 {round.round_no} 輪
                </div>
                <div className="ld-stage-gold" style={{ fontSize: 'clamp(42px, 5vw, 66px)', fontWeight: 900, lineHeight: 1.15 }}>
                  SẴN SÀNG
                </div>
                <div style={{ fontSize: 'clamp(28px, 3.4vw, 44px)', fontWeight: 700, color: '#fff8ed', letterSpacing: '0.1em' }}>
                  準備就緒
                </div>
                <div style={{ fontSize: 16, color: 'rgba(255, 248, 237, 0.85)', marginTop: 6 }}>
                  Chuẩn bị bắt đầu quay số... · 準備開始抽獎...
                </div>
              </div>
            ) : (
              <div style={{ padding: '24px 0' }}>
                <div className="ld-stage-gold" style={{ fontSize: 'clamp(36px, 5vw, 64px)', fontWeight: 900, letterSpacing: '0.04em' }}>
                  CHÚC MỪNG NĂM MỚI
                </div>
                <div style={{ fontSize: 'clamp(24px, 3vw, 40px)', fontWeight: 700, color: '#fff8ed', letterSpacing: '0.12em', marginTop: 10 }}>
                  新年快樂 · 尾牙抽獎
                </div>
                <div style={{ fontSize: 17, color: 'rgba(255, 248, 237, 0.84)', marginTop: 16 }}>
                  Chờ MC bắt đầu lượt quay tiếp theo... · 等待主持人開始下一輪抽獎...
                </div>
              </div>
            )}
          </div>

          {state && (
            <div className="ld-stage-metrics">
              <div className="ld-stage-metric">
                <div style={{ fontSize: 12, color: 'rgba(255, 248, 237, 0.78)' }}>Số lượt quay còn lại · 剩餘抽獎次數</div>
                <div style={{ fontSize: 'clamp(18px, 4.5vw, 26px)', fontWeight: 700, color: '#fff' }}>{state.remaining_participants}</div>
              </div>
              <div className="ld-stage-metric">
                <div style={{ fontSize: 12, color: 'rgba(255, 248, 237, 0.78)' }}>Số phiếu còn lại · 剩餘籤數</div>
                <div className="ld-stage-gold" style={{ fontSize: 'clamp(18px, 4.5vw, 26px)', fontWeight: 700 }}>{state.remaining_tickets}</div>
              </div>
              <div className="ld-stage-metric">
                <div style={{ fontSize: 12, color: 'rgba(255, 248, 237, 0.78)' }}>Số người đã trúng · 已中獎人數</div>
                <div style={{ fontSize: 'clamp(18px, 4.5vw, 26px)', fontWeight: 700, color: '#9ef0b5' }}>{state.winners.length}</div>
              </div>
            </div>
          )}
        </div>

        {/* Winners sidebar */}
        <aside className="ld-stage-side">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
            <span style={{ fontSize: 13, fontWeight: 700, letterSpacing: '0.08em', textTransform: 'uppercase', color: '#f5d68a' }}>
              Đã trúng thưởng · 中獎名單
            </span>
            <span className="ld-mono" style={{ fontSize: 12, color: '#f5d68a', background: 'rgba(245, 214, 138, 0.18)', padding: '2px 10px', borderRadius: 999 }}>
              {winnersReversed.length}
            </span>
          </div>
          <div className="ld-winner-list">
            {winnersReversed.length === 0 ? (
              <div style={{ fontSize: 13, color: 'rgba(255, 248, 237, 0.6)', textAlign: 'center', padding: '32px 0' }}>
                <div>Chưa có người trúng thưởng</div>
                <div style={{ marginTop: 4 }}>尚無中獎者</div>
              </div>
            ) : (
              winnersReversed.map((w) => (
                <div key={w.round_no} className="ld-winner-item">
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12, color: '#f5d68a', fontWeight: 700 }}>
                    <span>Lượt #{w.round_no} · 第 {w.round_no} 輪</span>
                    <span className="ld-mono">#{w.winning_ticket_no}</span>
                  </div>
                  <div style={{ fontSize: 15, fontWeight: 700, color: '#fff', marginTop: 2 }}>
                    {w.winner_full_name || w.winner_employee_code}
                    {w.winner_chinese_name && (
                      <span style={{ fontWeight: 500, color: 'rgba(255, 248, 237, 0.88)', marginLeft: 6 }}>
                        {w.winner_chinese_name}
                      </span>
                    )}
                  </div>
                  <div className="ld-mono" style={{ fontSize: 11, color: 'rgba(255, 248, 237, 0.72)', marginTop: 2 }}>
                    {w.winner_employee_code} · {w.winner_department_name || '—'}
                    {w.winner_is_business_trip && (
                      <span
                        style={{
                          marginLeft: 6,
                          padding: '1px 6px',
                          borderRadius: 999,
                          background: 'rgba(14, 116, 144, 0.65)',
                          color: '#e0f2fe',
                          fontWeight: 700,
                          fontSize: 10,
                        }}
                      >
                        Công tác · 出差
                      </span>
                    )}
                  </div>
                </div>
              ))
            )}
          </div>
        </aside>
      </div>
    </div>
  );
};
