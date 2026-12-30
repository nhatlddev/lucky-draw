import React, { useMemo, useState } from 'react';
import {
  Alert,
  AutoComplete,
  Button,
  Checkbox,
  Col,
  Descriptions,
  Empty,
  Form,
  Input,
  InputNumber,
  message,
  Modal,
  Popconfirm,
  QRCode,
  Row,
  Select,
  Space,
  Switch,
  Table,
  Tag,
  Typography,
  Upload,
} from 'antd';
import type { UploadFile } from 'antd';
import {
  ApartmentOutlined,
  BarChartOutlined,
  CopyOutlined,
  DeleteOutlined,
  DesktopOutlined,
  DownloadOutlined,
  EditOutlined,
  FileExcelOutlined,
  FlagOutlined,
  KeyOutlined,
  LockOutlined,
  LogoutOutlined,
  MobileOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
  TeamOutlined,
  TrophyOutlined,
  UploadOutlined,
} from '@ant-design/icons';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  api,
  formatTicketNumbers,
} from '../api';
import {
  getParticipantStatusMeta,
  getSessionStatusMeta,
  LanguageSelect,
  useI18n,
} from '../i18n';
import type {
  AdminSession,
  AdminUser,
  DatabaseInfo,
  ExcelImportResult,
  Participant,
  SimulationResult,
  UserRole,
} from '../types';

interface AdminDashboardProps {
  username: string;
  role: string;
  branchId: number | null;
  branchName: string | null;
  database?: DatabaseInfo;
  onLogout: () => void;
  onNavigate: (path: string) => void;
}

export const AdminDashboard: React.FC<AdminDashboardProps> = ({
  username,
  role,
  branchId,
  branchName,
  database,
  onLogout,
  onNavigate,
}) => {
  const { locale, t } = useI18n();
  const isSuperAdmin = role === 'admin' && !branchId;
  const sessionStatusMeta = useMemo(() => getSessionStatusMeta(locale), [locale]);
  const participantStatusMeta = useMemo(() => getParticipantStatusMeta(locale), [locale]);
  const qc = useQueryClient();
  const [branchFilter, setBranchFilter] = useState<number | undefined>(undefined);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [searchText, setSearchText] = useState('');
  const [statusFilter, setStatusFilter] = useState<
    'ALL' | 'ELIGIBLE' | 'WON' | 'REMOVED' | 'EXCLUDED' | 'ABSENT' | 'BUSINESS_TRIP' | 'MATERNITY_REMOTE'
  >('ALL');
  const [busy, setBusy] = useState(false);

  // Password confirmation modal (Delete / Finish)
  const [pwdModalAction, setPwdModalAction] = useState<'delete' | 'finish' | null>(null);
  const [pwdInput, setPwdInput] = useState('');
  const [pwdError, setPwdError] = useState('');

  // Create / manage branch modal
  const [branchModalOpen, setBranchModalOpen] = useState(false);
  const [newBranchName, setNewBranchName] = useState('');

  // Create / Edit session modal
  const [sessionModalOpen, setSessionModalOpen] = useState(false);
  const [editingSession, setEditingSession] = useState<AdminSession | null>(null);
  const [sessionForm] = Form.useForm();

  // Excel import modal
  const [importModalOpen, setImportModalOpen] = useState(false);
  const [importBranchName, setImportBranchName] = useState('');
  const [importReplace, setImportReplace] = useState(false);
  const [importFileList, setImportFileList] = useState<UploadFile[]>([]);
  const [importReport, setImportReport] = useState<ExcelImportResult | null>(null);

  // Simulation
  const [simResult, setSimResult] = useState<SimulationResult | null>(null);
  const [simIterations, setSimIterations] = useState<number>(10000);

  // Share MC PIN modal
  const [pinModalOpen, setPinModalOpen] = useState(false);

  // User management modal (Super Admin only)
  const [usersModalOpen, setUsersModalOpen] = useState(false);
  const [userForm] = Form.useForm();
  const [userFormRole, setUserFormRole] = useState<UserRole>('branch_admin');
  const [resetPwdTarget, setResetPwdTarget] = useState<AdminUser | null>(null);
  const [resetPwdValue, setResetPwdValue] = useState('');

  const branchesQuery = useQuery({
    queryKey: ['admin-branches'],
    queryFn: api.adminBranches,
  });

  const usersQuery = useQuery({
    queryKey: ['admin-users'],
    queryFn: api.adminUsers,
    enabled: isSuperAdmin && usersModalOpen,
  });

  const sessionsQuery = useQuery({
    queryKey: ['admin-sessions', branchFilter],
    queryFn: () => api.adminSessions(branchFilter),
  });

  const sessions = useMemo(() => sessionsQuery.data ?? [], [sessionsQuery.data]);
  const selectedSession = useMemo(() => {
    if (sessions.length === 0) {
      return null;
    }

    return sessions.find((s) => s.id === selectedId) ?? sessions[0];
  }, [sessions, selectedId]);

  const participantsQuery = useQuery({
    queryKey: ['admin-participants', selectedSession?.id],
    queryFn: () => api.adminParticipants(selectedSession!.id),
    enabled: !!selectedSession,
  });

  const branchOptions = useMemo(
    () => (branchesQuery.data ?? []).map((b) => ({ value: b.name })),
    [branchesQuery.data]
  );

  const statusCounts = useMemo(() => {
    const list = participantsQuery.data?.participants ?? [];
    let eligible = 0;
    let won = 0;
    let excluded = 0;
    let absent = 0;
    let businessTrip = 0;
    let maternityRemote = 0;
    for (const p of list) {
      if (p.status === 'ELIGIBLE') {
        eligible += 1;
      } else if (p.status === 'WON') {
        won += 1;
      } else if (p.status === 'EXCLUDED') {
        excluded += 1;
      } else if (p.status === 'ABSENT') {
        absent += 1;
      }

      if (p.is_business_trip) {
        businessTrip += 1;
      }

      if (p.is_maternity_leave || p.is_remote) {
        maternityRemote += 1;
      }
    }

    return {
      all: list.length,
      eligible,
      won,
      removed: excluded + absent,
      excluded,
      absent,
      businessTrip,
      maternityRemote,
    };
  }, [participantsQuery.data]);

  const filteredParticipants = useMemo(() => {
    const list = participantsQuery.data?.participants ?? [];
    const q = searchText.trim().toLowerCase();
    return list.filter((p) => {
      if (statusFilter === 'REMOVED') {
        if (p.status !== 'EXCLUDED' && p.status !== 'ABSENT') {
          return false;
        }
      } else if (statusFilter === 'BUSINESS_TRIP') {
        if (!p.is_business_trip) {
          return false;
        }
      } else if (statusFilter === 'MATERNITY_REMOTE') {
        if (!p.is_maternity_leave && !p.is_remote) {
          return false;
        }
      } else if (statusFilter !== 'ALL' && p.status !== statusFilter) {
        return false;
      }

      if (!q) {
        return true;
      }

      return (
        p.employee_code.toLowerCase().includes(q) ||
        (p.full_name ?? '').toLowerCase().includes(q) ||
        (p.chinese_name ?? '').toLowerCase().includes(q) ||
        (p.department_name ?? '').toLowerCase().includes(q)
      );
    });
  }, [participantsQuery.data, searchText, statusFilter]);

  const refreshAll = async () => {
    await Promise.all([
      qc.invalidateQueries({ queryKey: ['admin-branches'] }),
      qc.invalidateQueries({ queryKey: ['admin-sessions'] }),
      qc.invalidateQueries({ queryKey: ['admin-participants'] }),
    ]);
  };

  const handleCreateBranch = async () => {
    const trimmed = newBranchName.trim();
    if (!trimmed) {
      message.warning(t('branchNameRequired'));
      return;
    }

    const existing = (branchesQuery.data ?? []).find(
      (b) => b.name.toLowerCase() === trimmed.toLowerCase()
    );
    if (existing) {
      message.info(t('branchExists', { name: existing.name }));
      return;
    }

    setBusy(true);
    try {
      const created = await api.adminCreateBranch(trimmed);
      setNewBranchName('');
      await qc.invalidateQueries({ queryKey: ['admin-branches'] });
      message.success(t('branchCreated', { name: created.name }));
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('branchCreateFail'));
    } finally {
      setBusy(false);
    }
  };

  const openCreateModal = () => {
    setEditingSession(null);
    sessionForm.setFieldsValue({
      name: '',
      branch_name: isSuperAdmin ? '' : (branchName ?? ''),
      source_session_id: undefined,
    });
    setSessionModalOpen(true);
  };

  const handleCreateUser = async () => {
    const values = await userForm.validateFields();
    const roleVal: UserRole = values.role;
    if (roleVal === 'branch_admin' && !values.branch_id) {
      message.warning(t('userBranchRequired'));
      return;
    }

    setBusy(true);
    try {
      const created = await api.adminCreateUser({
        username: values.username.trim(),
        password: values.password,
        role: roleVal,
        branch_id: roleVal === 'branch_admin' ? Number(values.branch_id) : null,
      });
      userForm.resetFields();
      userForm.setFieldsValue({ role: 'branch_admin' });
      setUserFormRole('branch_admin');
      await qc.invalidateQueries({ queryKey: ['admin-users'] });
      message.success(t('userCreated', { name: created.username }));
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('userCreateFail'));
    } finally {
      setBusy(false);
    }
  };

  const handleResetUserPwd = async () => {
    if (!resetPwdTarget || resetPwdValue.length < 6) {
      message.warning(t('userResetPwdPlaceholder'));
      return;
    }

    setBusy(true);
    try {
      await api.adminResetUserPassword(resetPwdTarget.id, resetPwdValue);
      setResetPwdTarget(null);
      setResetPwdValue('');
      message.success(t('userPwdUpdated'));
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('updateFail'));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteUser = async (target: AdminUser) => {
    setBusy(true);
    try {
      await api.adminDeleteUser(target.id);
      await qc.invalidateQueries({ queryKey: ['admin-users'] });
      message.success(t('userDeleted'));
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('deleteFail'));
    } finally {
      setBusy(false);
    }
  };

  const openEditModal = (s: AdminSession) => {
    setEditingSession(s);
    sessionForm.setFieldsValue({
      name: s.name,
      branch_name: s.branch_name,
    });
    setSessionModalOpen(true);
  };

  const handleSaveSession = async () => {
    const values = await sessionForm.validateFields();
    setBusy(true);
    try {
      const sourceSessionId: number | undefined = !editingSession && values.source_session_id
        ? Number(values.source_session_id)
        : undefined;
      const payload = {
        name: values.name.trim(),
        branch_name: values.branch_name.trim(),
        ...(sourceSessionId ? { source_session_id: sourceSessionId } : {}),
      };
      const saved = editingSession
        ? await api.adminUpdateSession(editingSession.id, payload)
        : await api.adminCreateSession(payload);
      setSelectedId(saved.id);
      setSessionModalOpen(false);
      message.success(
        editingSession
          ? t('sessionUpdated')
          : sourceSessionId
            ? t('sessionCreatedCloned')
            : t('sessionCreated')
      );
      await refreshAll();
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('saveFail'));
    } finally {
      setBusy(false);
    }
  };

  const openPwdModal = (action: 'delete' | 'finish') => {
    setPwdInput('');
    setPwdError('');
    setPwdModalAction(action);
  };

  const handleConfirmPwdAction = async () => {
    if (!selectedSession || !pwdModalAction) {
      return;
    }

    if (!pwdInput) {
      setPwdError(t('confirmPwdRequired'));
      return;
    }

    setBusy(true);
    setPwdError('');
    try {
      if (pwdModalAction === 'delete') {
        await api.adminDeleteSession(selectedSession.id, pwdInput);
        setSelectedId(null);
        setSimResult(null);
        message.success(t('sessionDeleted'));
      } else {
        await api.adminFinishSession(selectedSession.id, pwdInput);
        message.success(t('finishSuccess'));
      }

      setPwdModalAction(null);
      setPwdInput('');
      await refreshAll();
    } catch (err) {
      setPwdError(
        err instanceof Error
          ? err.message
          : t(pwdModalAction === 'delete' ? 'deleteFail' : 'finishFail')
      );
    } finally {
      setBusy(false);
    }
  };

  const handleTogglePartyFilter = async (exclude: boolean) => {
    if (!selectedSession) {
      return;
    }

    setBusy(true);
    try {
      await api.adminSetPartyFilter(selectedSession.id, exclude);
      message.success(exclude ? t('partyFilterUpdatedOn') : t('partyFilterUpdatedOff'));
      await refreshAll();
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('updateFail'));
    } finally {
      setBusy(false);
    }
  };

  const openImportModal = () => {
    if (!selectedSession) {
      return;
    }

    setImportBranchName(selectedSession.branch_name);
    setImportReplace(!!selectedSession.excel_filename);
    setImportFileList([]);
    setImportReport(null);
    setImportModalOpen(true);
  };

  const handleImportSubmit = async () => {
    if (!selectedSession) {
      return;
    }

    const file = importFileList[0]?.originFileObj;
    if (!file) {
      message.warning(t('importSelectFile'));
      return;
    }

    setBusy(true);
    try {
      const report = await api.adminImportExcel(
        selectedSession.id,
        file,
        importBranchName,
        importReplace
      );
      setImportReport(report);
      message.success(t('importSuccess', { count: report.imported_rows }));
      await refreshAll();
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('importFail'));
    } finally {
      setBusy(false);
    }
  };

  const handleToggleEligible = async (p: Participant, eligible: boolean) => {
    if (!selectedSession) {
      return;
    }

    try {
      await api.adminUpdateEligibility(selectedSession.id, p.id, eligible);
      await refreshAll();
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('updateFail'));
    }
  };

  const handleLock = async () => {
    if (!selectedSession) {
      return;
    }

    setBusy(true);
    try {
      await api.adminLockSession(selectedSession.id);
      message.success(t('lockSuccess'));
      await refreshAll();
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('lockFail'));
    } finally {
      setBusy(false);
    }
  };

  const handleRotatePin = async () => {
    if (!selectedSession) {
      return;
    }

    setBusy(true);
    try {
      await api.adminRotatePin(selectedSession.id);
      message.success(t('rotatePinSuccess'));
      await refreshAll();
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('rotatePinFail'));
    } finally {
      setBusy(false);
    }
  };

  const handleSimulate = async () => {
    if (!selectedSession) {
      return;
    }

    setBusy(true);
    try {
      setSimResult(await api.adminSimulate(selectedSession.id, simIterations));
    } catch (err) {
      message.error(err instanceof Error ? err.message : t('simulateFail'));
    } finally {
      setBusy(false);
    }
  };

  const copyText = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      message.success(t('copied', { label }));
    } catch {
      message.info(text);
    }
  };

  const pData = participantsQuery.data;
  const mcUrl = selectedSession ? `${window.location.origin}/mc/${selectedSession.public_id}` : '';
  const stageUrl = selectedSession ? `${window.location.origin}/stage/${selectedSession.public_id}` : '';
  const lookupUrl = selectedSession ? `${window.location.origin}/lookup/${selectedSession.public_id}` : '';
  const numLocale = locale === 'zh-TW' ? 'zh-TW' : 'vi-VN';

  return (
    <div>
      <header className="ld-topbar">
        <div className="ld-brand" onClick={() => onNavigate('/')}>
          <span className="ld-brand-mark">福</span>
          <span>{t('appTitle')}</span>
        </div>
        <Space wrap size="small">
          <Button
            type="text"
            icon={<DesktopOutlined />}
            href={selectedSession ? `/stage/${selectedSession.public_id}` : '/stage'}
            target="_blank"
            rel="noopener noreferrer"
          >
            {t('stage')}
          </Button>
          <Button
            type="text"
            icon={<MobileOutlined />}
            href={selectedSession ? `/mc/${selectedSession.public_id}` : '/mc'}
            target="_blank"
            rel="noopener noreferrer"
          >
            {t('mc')}
          </Button>
          <Button
            type="text"
            icon={<SearchOutlined />}
            href={selectedSession ? `/lookup/${selectedSession.public_id}` : '/lookup'}
            target="_blank"
            rel="noopener noreferrer"
          >
            {t('lookup')}
          </Button>
          <LanguageSelect />
          {database && (
            <Tag
              color={
                database.backend === 'postgres'
                  ? 'blue'
                  : database.backend === 'mssql'
                    ? 'geekblue'
                    : 'default'
              }
              style={{ marginInlineEnd: 0 }}
            >
              DB: {database.backend.toUpperCase()}
            </Tag>
          )}
          <Tag color={isSuperAdmin ? 'gold' : 'blue'} style={{ marginInlineEnd: 0 }}>
            {username} · {isSuperAdmin ? t('roleSuperAdmin') : (branchName ?? t('roleBranchAdmin'))}
          </Tag>
          <Button type="text" icon={<LogoutOutlined />} onClick={onLogout}>
            {t('logout')}
          </Button>
        </Space>
      </header>

      <main className="ld-page">
        <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 12, marginBottom: 18 }}>
          <div>
            <Typography.Title level={3} style={{ margin: 0, color: '#2c1810' }}>
              {t('adminHeading')}
            </Typography.Title>
            <Typography.Text type="secondary">
              {isSuperAdmin
                ? t('adminSubheading')
                : t('branchScopeHint', { branch: branchName ?? '—' })}
            </Typography.Text>
          </div>
          <Space wrap>
            {isSuperAdmin && (
              <>
                <Button
                  icon={<TeamOutlined />}
                  size="large"
                  onClick={() => {
                    userForm.setFieldsValue({ username: '', password: '', role: 'branch_admin', branch_id: undefined });
                    setUserFormRole('branch_admin');
                    setUsersModalOpen(true);
                  }}
                >
                  {t('manageUsersBtn')}
                </Button>
                <Button
                  icon={<ApartmentOutlined />}
                  size="large"
                  onClick={() => {
                    setNewBranchName('');
                    setBranchModalOpen(true);
                  }}
                >
                  {t('createBranchBtn')}
                </Button>
              </>
            )}
            <Button type="primary" icon={<PlusOutlined />} size="large" onClick={openCreateModal}>
              {t('createSessionBtn')}
            </Button>
          </Space>
        </div>

        <Row gutter={[20, 20]}>
          {/* Left sidebar: branches + sessions */}
          <Col xs={24} lg={7}>
            <div className="ld-card" style={{ padding: 16 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
                <Typography.Text strong>{t('sessionListTitle')}</Typography.Text>
                <Button type="text" size="small" icon={<ReloadOutlined />} onClick={() => void refreshAll()} />
              </div>

              {isSuperAdmin && (
                <Select
                  allowClear
                  placeholder={t('filterByBranch')}
                  style={{ width: '100%', marginBottom: 12 }}
                  value={branchFilter}
                  onChange={(v) => setBranchFilter(v)}
                  options={(branchesQuery.data ?? []).map((b) => ({ label: b.name, value: b.id }))}
                />
              )}

              {sessions.length === 0 ? (
                <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t('noSessions')} />
              ) : (
                <div className="ld-session-list">
                  {sessions.map((s) => {
                    const meta = sessionStatusMeta[s.status] ?? { label: s.status, color: 'default' };
                    const active = selectedSession?.id === s.id;
                    return (
                      <div
                        key={s.id}
                        className={`ld-session-item ${active ? 'ld-session-item-active' : ''}`}
                        onClick={() => {
                          setSelectedId(s.id);
                          setSimResult(null);
                        }}
                      >
                        <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, alignItems: 'flex-start' }}>
                          <Typography.Text strong style={{ color: active ? '#c01e26' : '#2c1810' }}>
                            {s.name}
                          </Typography.Text>
                          <Tag color={meta.color} style={{ marginInlineEnd: 0 }}>{meta.label}</Tag>
                        </div>
                        <div style={{ fontSize: 12, color: '#6e594d', marginTop: 6, display: 'flex', flexWrap: 'wrap', gap: '4px 12px' }}>
                          <span>{t('branchLabel')}: <b>{s.branch_name}</b></span>
                          <span>{s.total_participants} {t('employeeUnit')} · {s.total_tickets} {t('ticketsUnit')}</span>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </Col>

          {/* Right detail pane */}
          <Col xs={24} lg={17}>
            {!selectedSession ? (
              <div className="ld-card" style={{ padding: 48, textAlign: 'center' }}>
                <Empty description={t('selectSessionEmpty')} />
              </div>
            ) : (
              <Space direction="vertical" size={16} style={{ width: '100%' }}>
                {/* Session summary card */}
                <div className="ld-card" style={{ padding: 20 }}>
                  <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'flex-start', gap: 12 }}>
                    <div>
                      <Space wrap align="center">
                        <Typography.Title level={4} style={{ margin: 0 }}>{selectedSession.name}</Typography.Title>
                        <Tag color={(sessionStatusMeta[selectedSession.status] ?? { color: 'default' }).color}>
                          {(sessionStatusMeta[selectedSession.status] ?? { label: selectedSession.status }).label}
                        </Tag>
                      </Space>
                      <div style={{ fontSize: 13, color: '#6e594d', marginTop: 6 }}>
                        {t('branchLabel')}: <b>{selectedSession.branch_name}</b>
                        {' · '}{t('statBusinessTrip')}: <b>{statusCounts.businessTrip}</b>
                        {' · '}{t('statMaternityRemote')}: <b>{statusCounts.maternityRemote}</b>
                      </div>
                      {selectedSession.excel_filename && (
                        <div style={{ fontSize: 12, color: '#6e594d', marginTop: 4 }}>
                          <FileExcelOutlined style={{ color: '#2b7a40', marginRight: 6 }} />
                          {t('excelFileLabel')}: <b>{selectedSession.excel_filename}</b>
                        </div>
                      )}
                    </div>

                    <Space wrap>
                      {selectedSession.status === 'DRAFT' ? (
                        <>
                          <Button icon={<EditOutlined />} onClick={() => openEditModal(selectedSession)}>
                            {t('edit')}
                          </Button>
                          <Button
                            type="primary"
                            ghost
                            icon={<UploadOutlined />}
                            onClick={openImportModal}
                          >
                            {selectedSession.excel_filename ? t('reimportExcel') : t('importExcel')}
                          </Button>
                          <Popconfirm
                            title={t('lockConfirmTitle')}
                            description={t('lockConfirmDesc')}
                            okText={t('lockBtn')}
                            cancelText={t('cancel')}
                            onConfirm={handleLock}
                          >
                            <Button type="primary" icon={<LockOutlined />} loading={busy}>
                              {t('lockBtn')}
                            </Button>
                          </Popconfirm>
                        </>
                      ) : (
                        <>
                          <Button icon={<KeyOutlined />} onClick={() => setPinModalOpen(true)}>
                            {t('mcPinBtn')}
                          </Button>
                          <Button
                            type="primary"
                            icon={<MobileOutlined />}
                            href={`/mc/${selectedSession.public_id}`}
                            target="_blank"
                            rel="noopener noreferrer"
                          >
                            {t('openMc')}
                          </Button>
                          <Button
                            icon={<DesktopOutlined />}
                            href={`/stage/${selectedSession.public_id}`}
                            target="_blank"
                            rel="noopener noreferrer"
                          >
                            {t('openLed')}
                          </Button>
                          {selectedSession.status !== 'FINISHED' && (
                            <Button
                              danger
                              icon={<FlagOutlined />}
                              loading={busy}
                              onClick={() => openPwdModal('finish')}
                            >
                              {t('finishBtn')}
                            </Button>
                          )}
                        </>
                      )}
                      <Button
                        danger
                        icon={<DeleteOutlined />}
                        loading={busy}
                        onClick={() => openPwdModal('delete')}
                      />
                    </Space>
                  </div>

                  {/* Admin-only Party Filter toggle */}
                  <div
                    style={{
                      marginTop: 14,
                      padding: '12px 14px',
                      borderRadius: 12,
                      border: `1px solid ${selectedSession.exclude_maternity_remote ? '#d99b6a' : '#ebdfd0'}`,
                      background: selectedSession.exclude_maternity_remote ? '#fff7f0' : '#fdfaf5',
                      display: 'flex',
                      flexWrap: 'wrap',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 12,
                    }}
                  >
                    <div style={{ minWidth: 200, flex: 1 }}>
                      <div style={{ fontWeight: 700, fontSize: 13, color: '#2c1810' }}>
                        {t('partyFilterLabel')}
                      </div>
                      <div style={{ fontSize: 12, color: '#6e594d', marginTop: 2 }}>
                        {selectedSession.exclude_maternity_remote
                          ? t('partyFilterOnHint', { n: statusCounts.maternityRemote })
                          : t('partyFilterOffHint', { n: statusCounts.maternityRemote })}
                      </div>
                    </div>
                    <Switch
                      checked={selectedSession.exclude_maternity_remote}
                      loading={busy}
                      disabled={selectedSession.status === 'FINISHED'}
                      onChange={(checked) => void handleTogglePartyFilter(checked)}
                    />
                  </div>

                  {pData && (
                    <>
                      <Row gutter={[12, 12]} style={{ marginTop: 14 }}>
                        <Col xs={12} md={6}>
                          <div className="ld-stat-tile">
                            <div className="ld-stat-label">{t('importedCount')}</div>
                            <div className="ld-stat-value">{pData.total_participants}</div>
                          </div>
                        </Col>
                        <Col xs={12} md={6}>
                          <div className="ld-stat-tile">
                            <div className="ld-stat-label">{t('eligibleCount')}</div>
                            <div className="ld-stat-value" style={{ color: '#2b7a40' }}>{pData.eligible_participants}</div>
                          </div>
                        </Col>
                        <Col xs={12} md={6}>
                          <div className="ld-stat-tile">
                            <div className="ld-stat-label">{t('totalTickets')}</div>
                            <div className="ld-stat-value" style={{ color: '#c01e26' }}>{pData.total_tickets}</div>
                          </div>
                        </Col>
                        <Col xs={12} md={6}>
                          <div className="ld-stat-tile" style={statusCounts.maternityRemote > 0 ? { borderColor: '#d99b6a', background: '#fff7f0' } : undefined}>
                            <div className="ld-stat-label">{t('statMaternityRemote')}</div>
                            <div className="ld-stat-value" style={{ color: statusCounts.maternityRemote > 0 ? '#b45309' : '#6e594d' }}>
                              {statusCounts.maternityRemote}
                            </div>
                          </div>
                        </Col>
                      </Row>

                      {pData.tiers.length > 0 && (
                        <div style={{ marginTop: 14 }}>
                          <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 8, color: '#2c1810' }}>
                            {t('tierDistTitle')}
                          </div>
                          <Row gutter={[10, 10]}>
                            {pData.tiers.map((tier) => (
                              <Col xs={12} sm={6} key={tier.ticket_count}>
                                <div style={{ border: '1px solid #ebdfd0', borderRadius: 10, padding: '10px 12px', background: '#fff' }}>
                                  <div style={{ fontWeight: 600, fontSize: 13 }}>
                                    {t('tierLabelTickets', { n: tier.ticket_count })}
                                  </div>
                                  <div style={{ fontSize: 12, color: '#6e594d' }}>
                                    {t('tierPeopleTickets', { people: tier.employee_count, tickets: tier.total_tickets })}
                                  </div>
                                  <div style={{ fontSize: 12, color: '#cc9326', fontWeight: 700, marginTop: 2 }}>
                                    {t('tierShare', { percent: tier.share_percent })}
                                  </div>
                                </div>
                              </Col>
                            ))}
                          </Row>
                        </div>
                      )}
                    </>
                  )}

                  <hr className="ld-gold-rule" style={{ margin: '18px 0 14px' }} />
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
                    <Button
                      icon={<DownloadOutlined />}
                      href={`/api/v1/admin/sessions/${selectedSession.id}/export/participants.xlsx`}
                    >
                      {t('exportTickets')}
                    </Button>
                    <Button
                      icon={<TrophyOutlined />}
                      href={`/api/v1/admin/sessions/${selectedSession.id}/export/winners.xlsx`}
                    >
                      {t('exportWinners')}
                    </Button>
                    <div className="ld-toolbar-end">
                      <InputNumber
                        min={1000}
                        max={100000}
                        step={1000}
                        value={simIterations}
                        onChange={(v) => setSimIterations(Number(v) || 10000)}
                        style={{ width: 110 }}
                      />
                      <Button icon={<BarChartOutlined />} loading={busy} onClick={() => void handleSimulate()}>
                        {t('simulateBtn')}
                      </Button>
                    </div>
                  </div>
                </div>

                {/* Simulation result */}
                {simResult && (
                  <div className="ld-card" style={{ padding: 18 }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 10 }}>
                      <Typography.Text strong>
                        {t('simResultTitle', { n: simResult.iterations.toLocaleString(numLocale) })}
                      </Typography.Text>
                      <span style={{ fontSize: 12, color: '#6e594d' }}>
                        Chi-Square: <b>{simResult.chi_square_statistic}</b> (df = {simResult.degrees_of_freedom})
                      </span>
                    </div>
                    <Table
                      size="small"
                      pagination={false}
                      rowKey="key"
                      scroll={{ x: 640 }}
                      dataSource={simResult.tier_results}
                      columns={[
                        { title: t('simGroupCol'), dataIndex: 'key' },
                        { title: t('simEmpCol'), dataIndex: 'employee_count' },
                        { title: t('simTicketsCol'), dataIndex: 'ticket_count' },
                        { title: t('simWinsCol'), dataIndex: 'simulated_wins', render: (v: number) => v.toLocaleString(numLocale) },
                        { title: t('simExpectedCol'), dataIndex: 'expected_percent', render: (v: number) => `${v}%` },
                        { title: t('simActualCol'), dataIndex: 'actual_percent', render: (v: number) => `${v}%` },
                        { title: t('simDiffCol'), dataIndex: 'diff_percent', render: (v: number) => `${v > 0 ? '+' : ''}${v}%` },
                      ]}
                    />
                  </div>
                )}

                {/* Participants table */}
                <div className="ld-card" style={{ padding: 18 }}>
                  <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 10, marginBottom: 12 }}>
                    <Typography.Text strong>{t('participantsTitle')}</Typography.Text>
                    <Space wrap size={8} style={{ width: '100%', maxWidth: 490, justifyContent: 'flex-end' }}>
                      <Select
                        value={statusFilter}
                        onChange={setStatusFilter}
                        placeholder={t('filterStatusPlaceholder')}
                        style={{ minWidth: 180 }}
                        options={[
                          { value: 'ALL', label: t('filterAll', { n: statusCounts.all }) },
                          { value: 'ELIGIBLE', label: t('filterEligible', { n: statusCounts.eligible }) },
                          { value: 'WON', label: t('filterWon', { n: statusCounts.won }) },
                          { value: 'REMOVED', label: t('filterRemoved', { n: statusCounts.removed }) },
                          { value: 'EXCLUDED', label: t('filterExcluded', { n: statusCounts.excluded }) },
                          { value: 'ABSENT', label: t('filterAbsent', { n: statusCounts.absent }) },
                          { value: 'BUSINESS_TRIP', label: t('filterBusinessTrip', { n: statusCounts.businessTrip }) },
                          { value: 'MATERNITY_REMOTE', label: t('filterMaternityRemote', { n: statusCounts.maternityRemote }) },
                        ]}
                      />
                      <Input
                        allowClear
                        prefix={<SearchOutlined />}
                        placeholder={t('searchPlaceholder')}
                        value={searchText}
                        onChange={(e) => setSearchText(e.target.value)}
                        style={{ width: '100%', maxWidth: 280 }}
                      />
                    </Space>
                  </div>
                  <Table<Participant>
                    size="small"
                    rowKey="id"
                    loading={participantsQuery.isLoading}
                    dataSource={filteredParticipants}
                    scroll={{ x: 960 }}
                    pagination={{ pageSize: 20, showSizeChanger: true, pageSizeOptions: [20, 50, 100] }}
                    columns={[
                      { title: t('colCode'), dataIndex: 'employee_code', className: 'ld-mono', width: 110 },
                      {
                        title: t('colName'),
                        dataIndex: 'full_name',
                        render: (v: string | null, p) => (
                          <div>
                            <div>{v || '—'}</div>
                            {p.chinese_name && <div style={{ fontSize: 12, color: '#6e594d' }}>{p.chinese_name}</div>}
                          </div>
                        ),
                      },
                      { title: t('colDept'), dataIndex: 'department_name', render: (v: string | null) => v || '—' },
                      { title: t('colTickets'), dataIndex: 'ticket_count', width: 70, render: (v: number) => <b>{v}</b> },
                      {
                        title: t('colTicketNumbers'),
                        key: 'ticket_numbers',
                        className: 'ld-mono',
                        width: 170,
                        render: (_, p) => (
                          <span style={{ fontSize: 12, wordBreak: 'break-word' }}>
                            {formatTicketNumbers(p.ticket_numbers, 0)}
                          </span>
                        ),
                      },
                      {
                        title: t('colFlags'),
                        key: 'flags',
                        width: 140,
                        render: (_, p) => (
                          <Space wrap size={[4, 4]}>
                            {p.is_business_trip && <Tag color="cyan" style={{ marginInlineEnd: 0 }}>{t('flagBusinessTrip')}</Tag>}
                            {p.is_maternity_leave && <Tag color="purple" style={{ marginInlineEnd: 0 }}>{t('flagMaternity')}</Tag>}
                            {p.is_remote && <Tag color="geekblue" style={{ marginInlineEnd: 0 }}>{t('flagRemote')}</Tag>}
                            {!p.is_business_trip && !p.is_maternity_leave && !p.is_remote && (
                              <span style={{ color: '#9c8b7f' }}>—</span>
                            )}
                          </Space>
                        ),
                      },
                      {
                        title: t('colStatus'),
                        dataIndex: 'status',
                        width: 120,
                        render: (s: string) => {
                          const meta = participantStatusMeta[s] ?? { label: s, color: 'default' };
                          return <Tag color={meta.color}>{meta.label}</Tag>;
                        },
                      },
                      {
                        title: t('colJoin'),
                        key: 'eligible',
                        width: 90,
                        render: (_, p) => (
                          <Switch
                            size="small"
                            checked={p.eligible}
                            disabled={selectedSession.status !== 'DRAFT'}
                            onChange={(checked) => void handleToggleEligible(p, checked)}
                          />
                        ),
                      },
                    ]}
                  />
                </div>
              </Space>
            )}
          </Col>
        </Row>
      </main>

      {/* Branch create / list modal */}
      <Modal
        open={branchModalOpen}
        title={t('branchModalTitle')}
        footer={<Button onClick={() => setBranchModalOpen(false)}>{t('close')}</Button>}
        onCancel={() => setBranchModalOpen(false)}
      >
        <Space direction="vertical" size={14} style={{ width: '100%' }}>
          <div style={{ display: 'flex', gap: 8 }}>
            <Input
              placeholder={t('branchInputPlaceholder')}
              value={newBranchName}
              onChange={(e) => setNewBranchName(e.target.value)}
              onPressEnter={() => void handleCreateBranch()}
            />
            <Button
              type="primary"
              icon={<PlusOutlined />}
              loading={busy}
              onClick={() => void handleCreateBranch()}
            >
              {t('add')}
            </Button>
          </div>
          <div>
            <Typography.Text type="secondary" style={{ display: 'block', marginBottom: 8, fontSize: 12 }}>
              {t('branchExistingHint')}
            </Typography.Text>
            {(branchesQuery.data ?? []).length === 0 ? (
              <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t('noBranches')} />
            ) : (
              <Space wrap size={[8, 8]}>
                {(branchesQuery.data ?? []).map((b) => (
                  <Tag
                    key={b.id}
                    color={branchFilter === b.id ? 'red' : 'default'}
                    style={{ cursor: 'pointer', padding: '2px 10px', marginInlineEnd: 0 }}
                    onClick={() => {
                      setBranchFilter(b.id);
                      setBranchModalOpen(false);
                    }}
                  >
                    {b.name}
                  </Tag>
                ))}
              </Space>
            )}
          </div>
        </Space>
      </Modal>

      {/* Create / Edit session modal */}
      <Modal
        open={sessionModalOpen}
        title={editingSession ? t('sessionEditTitle') : t('sessionCreateTitle')}
        okText={t('save')}
        cancelText={t('cancel')}
        confirmLoading={busy}
        onOk={() => void handleSaveSession()}
        onCancel={() => setSessionModalOpen(false)}
      >
        <Form form={sessionForm} layout="vertical">
          <Form.Item label={t('sessionNameLabel')} name="name" rules={[{ required: true, message: t('sessionNameRequired') }]}>
            <Input placeholder={t('sessionNamePlaceholder')} />
          </Form.Item>
          <Form.Item
            label={t('sessionBranchLabel')}
            name="branch_name"
            rules={[{ required: true, message: t('sessionBranchRequired') }]}
          >
            {isSuperAdmin ? (
              <AutoComplete options={branchOptions} placeholder={t('sessionBranchPlaceholder')} filterOption />
            ) : (
              <Input disabled />
            )}
          </Form.Item>
          {!editingSession && (
            <Form.Item label={t('sourceSessionLabel')} name="source_session_id">
              <Select
                allowClear
                placeholder={t('sourceSessionPlaceholder')}
                options={sessions
                  .filter((s) => !!s.excel_filename || s.total_participants > 0)
                  .map((s) => ({
                    value: s.id,
                    label: `${s.name} (${s.branch_name} · ${s.excel_filename ?? `${s.total_participants} ${t('employeeUnit')}`})`,
                  }))}
                onChange={(val) => {
                  if (!val) {
                    return;
                  }

                  const src = sessions.find((s) => s.id === val);
                  const currentBranch = (sessionForm.getFieldValue('branch_name') ?? '').trim();
                  if (src && !currentBranch) {
                    sessionForm.setFieldValue('branch_name', src.branch_name);
                  }
                }}
              />
            </Form.Item>
          )}
        </Form>
      </Modal>

      {/* Excel import modal */}
      <Modal
        open={importModalOpen}
        title={t('importModalTitle')}
        okText={t('importSubmitText')}
        cancelText={t('close')}
        confirmLoading={busy}
        onOk={() => void handleImportSubmit()}
        onCancel={() => setImportModalOpen(false)}
        width={620}
      >
        <Space direction="vertical" size={14} style={{ width: '100%' }}>
          <div>
            <div style={{ fontWeight: 500, marginBottom: 6 }}>{t('importBranchLabel')}</div>
            {isSuperAdmin ? (
              <AutoComplete
                style={{ width: '100%' }}
                options={branchOptions}
                value={importBranchName}
                onChange={(v) => setImportBranchName(v)}
                placeholder={t('sessionBranchPlaceholder')}
                filterOption
              />
            ) : (
              <Input value={branchName ?? importBranchName} disabled />
            )}
          </div>

          <Upload.Dragger
            accept=".xlsx,.xls"
            maxCount={1}
            fileList={importFileList}
            beforeUpload={() => false}
            onChange={({ fileList }) => setImportFileList(fileList)}
          >
            <p className="ant-upload-drag-icon">
              <FileExcelOutlined style={{ color: '#c01e26' }} />
            </p>
            <p className="ant-upload-text">{t('importDragText')}</p>
            <p className="ant-upload-hint">{t('importDragHint')}</p>
          </Upload.Dragger>

          {selectedSession?.excel_filename && (
            <Checkbox checked={importReplace} onChange={(e) => setImportReplace(e.target.checked)}>
              {t('importReplaceLabel', { file: selectedSession.excel_filename })}
            </Checkbox>
          )}

          {importReport && (
            <Alert
              type={importReport.warnings.length > 0 ? 'warning' : 'success'}
              showIcon
              message={t('importReportSummary', {
                count: importReport.imported_rows,
              })}
              description={
                importReport.warnings.length > 0 ? (
                  <div style={{ maxHeight: 140, overflowY: 'auto', fontSize: 12 }}>
                    {importReport.warnings.map((w, i) => (
                      <div key={i}>• {w}</div>
                    ))}
                  </div>
                ) : undefined
              }
            />
          )}
        </Space>
      </Modal>

      {/* MC PIN share modal */}
      <Modal
        open={pinModalOpen}
        title={t('pinModalTitle')}
        footer={<Button onClick={() => setPinModalOpen(false)}>{t('close')}</Button>}
        onCancel={() => setPinModalOpen(false)}
      >
        {selectedSession && (
          <Space direction="vertical" size={14} style={{ width: '100%' }}>
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 8,
                padding: 16,
                borderRadius: 12,
                border: '1px solid #ebdfd0',
                background: '#fdfaf5',
                textAlign: 'center',
              }}
            >
              <div
                style={{
                  padding: 8,
                  borderRadius: 10,
                  background: '#ffffff',
                  border: '1px solid #ebdfd0',
                  lineHeight: 0,
                }}
              >
                <QRCode
                  value={mcUrl}
                  size={168}
                  bordered={false}
                  color="#2c1810"
                  bgColor="#ffffff"
                  errorLevel="M"
                  type="svg"
                />
              </div>
              <Typography.Text strong style={{ fontSize: 13, color: '#2c1810' }}>
                {t('mcQrHint')}
              </Typography.Text>
              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                {selectedSession.name} · {selectedSession.branch_name}
              </Typography.Text>
            </div>
            <Descriptions column={1} bordered size="small">
              <Descriptions.Item label={t('pinLabel')}>
                <Space>
                  <Typography.Text strong className="ld-mono" style={{ fontSize: 20, color: '#c01e26', letterSpacing: 4 }}>
                    {selectedSession.mc_pin}
                  </Typography.Text>
                  <Button size="small" icon={<CopyOutlined />} onClick={() => void copyText(selectedSession.mc_pin, t('pinCopyLabel'))} />
                  <Button size="small" icon={<ReloadOutlined />} loading={busy} onClick={() => void handleRotatePin()}>
                    {t('rotatePinBtn')}
                  </Button>
                </Space>
              </Descriptions.Item>
              <Descriptions.Item label={t('mcLinkLabel')}>
                <Space wrap>
                  <span className="ld-mono" style={{ fontSize: 12, wordBreak: 'break-all' }}>{mcUrl}</span>
                  <Button size="small" icon={<CopyOutlined />} onClick={() => void copyText(mcUrl, t('mcLinkCopyLabel'))} />
                </Space>
              </Descriptions.Item>
              <Descriptions.Item label={t('ledLinkLabel')}>
                <Space wrap>
                  <span className="ld-mono" style={{ fontSize: 12, wordBreak: 'break-all' }}>{stageUrl}</span>
                  <Button size="small" icon={<CopyOutlined />} onClick={() => void copyText(stageUrl, t('ledLinkCopyLabel'))} />
                </Space>
              </Descriptions.Item>
              <Descriptions.Item label={t('lookupLinkLabel')}>
                <Space wrap>
                  <span className="ld-mono" style={{ fontSize: 12, wordBreak: 'break-all' }}>{lookupUrl}</span>
                  <Button size="small" icon={<CopyOutlined />} onClick={() => void copyText(lookupUrl, t('lookupLinkCopyLabel'))} />
                </Space>
              </Descriptions.Item>
            </Descriptions>
          </Space>
        )}
      </Modal>

      {/* Password confirmation modal for Delete / Finish session */}
      <Modal
        centered
        open={pwdModalAction !== null}
        title={pwdModalAction === 'delete' ? t('confirmPwdTitleDelete') : t('confirmPwdTitleFinish')}
        okText={pwdModalAction === 'delete' ? t('delete') : t('finishBtn')}
        cancelText={t('cancel')}
        okButtonProps={{ danger: true }}
        confirmLoading={busy}
        onOk={() => void handleConfirmPwdAction()}
        onCancel={() => {
          setPwdModalAction(null);
          setPwdInput('');
          setPwdError('');
        }}
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <Typography.Text>
            {selectedSession
              ? t(pwdModalAction === 'delete' ? 'confirmPwdDescDelete' : 'confirmPwdDescFinish', {
                  name: selectedSession.name,
                })
              : ''}
          </Typography.Text>
          <Input.Password
            autoFocus
            size="large"
            placeholder={t('confirmPwdPlaceholder')}
            value={pwdInput}
            onChange={(e) => {
              setPwdInput(e.target.value);
              if (pwdError) {
                setPwdError('');
              }
            }}
            onPressEnter={() => void handleConfirmPwdAction()}
          />
          {pwdError && <Alert type="error" showIcon message={pwdError} />}
        </Space>
      </Modal>

      {/* User management modal (Super Admin only) */}
      <Modal
        open={usersModalOpen}
        title={t('usersModalTitle')}
        width={760}
        footer={<Button onClick={() => setUsersModalOpen(false)}>{t('close')}</Button>}
        onCancel={() => setUsersModalOpen(false)}
      >
        <Space direction="vertical" size={16} style={{ width: '100%' }}>
          <div style={{ padding: 14, borderRadius: 12, border: '1px solid #ebdfd0', background: '#fdfaf5' }}>
            <div style={{ fontWeight: 600, marginBottom: 10 }}>{t('userCreateTitle')}</div>
            <Form form={userForm} layout="vertical" initialValues={{ role: 'branch_admin' }}>
              <Row gutter={[10, 0]}>
                <Col xs={24} sm={12}>
                  <Form.Item
                    label={t('usernameLabel')}
                    name="username"
                    rules={[{ required: true, min: 3 }]}
                  >
                    <Input placeholder="bd_admin" autoComplete="off" />
                  </Form.Item>
                </Col>
                <Col xs={24} sm={12}>
                  <Form.Item
                    label={t('passwordLabel')}
                    name="password"
                    rules={[{ required: true, min: 6 }]}
                  >
                    <Input.Password placeholder="••••••" autoComplete="new-password" />
                  </Form.Item>
                </Col>
                <Col xs={24} sm={10}>
                  <Form.Item label={t('userRoleLabel')} name="role" rules={[{ required: true }]}>
                    <Select
                      onChange={(v: UserRole) => {
                        setUserFormRole(v);
                        if (v === 'admin') {
                          userForm.setFieldValue('branch_id', undefined);
                        }
                      }}
                      options={[
                        { value: 'branch_admin', label: t('roleBranchAdmin') },
                        { value: 'admin', label: t('roleSuperAdmin') },
                      ]}
                    />
                  </Form.Item>
                </Col>
                <Col xs={24} sm={10}>
                  <Form.Item label={t('userBranchLabel')} name="branch_id">
                    <Select
                      allowClear
                      disabled={userFormRole === 'admin'}
                      placeholder={t('userBranchPlaceholder')}
                      options={(branchesQuery.data ?? []).map((b) => ({
                        value: b.id,
                        label: b.name,
                      }))}
                    />
                  </Form.Item>
                </Col>
                <Col xs={24} sm={4} style={{ display: 'flex', alignItems: 'flex-end' }}>
                  <Form.Item style={{ width: '100%' }}>
                    <Button type="primary" block loading={busy} onClick={() => void handleCreateUser()}>
                      {t('add')}
                    </Button>
                  </Form.Item>
                </Col>
              </Row>
            </Form>
          </div>

          <Table<AdminUser>
            size="small"
            rowKey="id"
            pagination={false}
            loading={usersQuery.isLoading}
            scroll={{ x: 560 }}
            dataSource={usersQuery.data ?? []}
            columns={[
              { title: t('usernameLabel'), dataIndex: 'username', className: 'ld-mono' },
              {
                title: t('userRoleLabel'),
                dataIndex: 'role',
                width: 140,
                render: (r: string, u) => {
                  const isSup = r === 'admin' && !u.branch_id;
                  return (
                    <Tag color={isSup ? 'gold' : 'blue'}>
                      {isSup ? t('roleSuperAdmin') : t('roleBranchAdmin')}
                    </Tag>
                  );
                },
              },
              {
                title: t('userBranchLabel'),
                dataIndex: 'branch_name',
                render: (v: string | null, u) =>
                  u.role === 'admin' && !u.branch_id ? t('userAllBranches') : (v || '—'),
              },
              {
                title: '',
                key: 'actions',
                width: 170,
                render: (_, u) => (
                  <Space size={6}>
                    <Button
                      size="small"
                      onClick={() => {
                        setResetPwdTarget(u);
                        setResetPwdValue('');
                      }}
                    >
                      {t('userResetPwdBtn')}
                    </Button>
                    <Popconfirm
                      title={t('userDeleteConfirm', { name: u.username })}
                      okText={t('delete')}
                      cancelText={t('cancel')}
                      onConfirm={() => void handleDeleteUser(u)}
                    >
                      <Button size="small" danger disabled={u.username === username || busy}>
                        {t('delete')}
                      </Button>
                    </Popconfirm>
                  </Space>
                ),
              },
            ]}
          />
        </Space>
      </Modal>

      {/* Reset user password modal */}
      <Modal
        centered
        open={resetPwdTarget !== null}
        title={resetPwdTarget ? t('userResetPwdTitle', { name: resetPwdTarget.username }) : ''}
        okText={t('save')}
        cancelText={t('cancel')}
        confirmLoading={busy}
        onOk={() => void handleResetUserPwd()}
        onCancel={() => {
          setResetPwdTarget(null);
          setResetPwdValue('');
        }}
      >
        <Input.Password
          autoFocus
          size="large"
          placeholder={t('userResetPwdPlaceholder')}
          value={resetPwdValue}
          onChange={(e) => setResetPwdValue(e.target.value)}
          onPressEnter={() => void handleResetUserPwd()}
        />
      </Modal>
    </div>
  );
};
