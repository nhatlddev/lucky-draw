import {
  AdminSession,
  AuthStatus,
  Branch,
  DatabaseChoiceInput,
  ExcelImportResult,
  LookupResult,
  Participant,
  ParticipantListResponse,
  PublicSession,
  RoundDto,
  SessionFormInput,
  SetupDatabaseResponse,
  SimulationResult,
  StageState,
  VerifyResult,
} from './types';

async function request<T>(url: string, init: RequestInit = {}): Promise<T> {
  const res = await fetch(url, {
    credentials: 'same-origin',
    ...init,
  });
  if (!res.ok) {
    let msg = `Lỗi HTTP ${res.status}`;
    try {
      const data = await res.json();
      if (data && typeof data.message === 'string') {
        msg = data.message;
      }
    } catch {
      // ignore non-json error body
    }

    throw new Error(msg);
  }

  return res.json() as Promise<T>;
}

function jsonInit(method: string, body?: unknown, extraHeaders?: Record<string, string>): RequestInit {
  return {
    method,
    headers: {
      ...(body !== undefined ? { 'Content-Type': 'application/json' } : {}),
      ...(extraHeaders ?? {}),
    },
    body: body !== undefined ? JSON.stringify(body) : undefined,
  };
}

export const api = {
  // Auth & setup wizard
  authStatus: () => request<AuthStatus>('/api/v1/auth/status'),
  testDatabase: (input: DatabaseChoiceInput) =>
    request<SetupDatabaseResponse>('/api/v1/setup/database/test', jsonInit('POST', input)),
  selectDatabase: (input: DatabaseChoiceInput) =>
    request<SetupDatabaseResponse>('/api/v1/setup/database', jsonInit('POST', input)),
  setup: (username: string, password: string) =>
    request<{ token: string; username: string; role: string }>('/api/v1/auth/setup', jsonInit('POST', { username, password })),
  login: (username: string, password: string) =>
    request<{ token: string; username: string; role: string }>('/api/v1/auth/login', jsonInit('POST', { username, password })),
  logout: () => request<{ ok: boolean }>('/api/v1/auth/logout', { method: 'POST' }),

  // Public
  publicBranches: () => request<Branch[]>('/api/v1/public/branches'),
  publicSessions: (branchId?: number) =>
    request<PublicSession[]>(`/api/v1/public/sessions${branchId ? `?branch_id=${branchId}` : ''}`),
  publicStage: (sessionId: number) => request<StageState>(`/api/v1/public/sessions/${sessionId}/stage`),
  publicVerify: (sessionId: number) => request<VerifyResult>(`/api/v1/public/sessions/${sessionId}/verify`),
  publicLookup: (sessionId: number, employeeCode: string) =>
    request<LookupResult>(`/api/v1/public/lookup?session_id=${sessionId}&employee_code=${encodeURIComponent(employeeCode)}`),

  // MC
  mcVerifyPin: (sessionId: number, pin: string) =>
    request<{ valid: boolean; session: PublicSession }>(`/api/v1/mc/sessions/${sessionId}/verify-pin`, jsonInit('POST', { pin })),
  mcState: (sessionId: number, pin?: string) =>
    request<StageState>(`/api/v1/mc/sessions/${sessionId}/state`, {
      headers: pin ? { 'X-MC-Pin': pin } : {},
    }),
  mcCommit: (sessionId: number, pin?: string) =>
    request<RoundDto>(`/api/v1/mc/sessions/${sessionId}/rounds/commit`, jsonInit('POST', undefined, pin ? { 'X-MC-Pin': pin } : {})),
  mcStart: (sessionId: number, roundNo: number, pin?: string, autoStopMs?: number) =>
    request<RoundDto>(
      `/api/v1/mc/sessions/${sessionId}/rounds/${roundNo}/start`,
      jsonInit('POST', autoStopMs ? { auto_stop_ms: autoStopMs } : undefined, pin ? { 'X-MC-Pin': pin } : {})
    ),
  mcStop: (sessionId: number, roundNo: number, clientSeed?: string, pin?: string) =>
    request<RoundDto>(
      `/api/v1/mc/sessions/${sessionId}/rounds/${roundNo}/stop`,
      jsonInit('POST', { client_seed: clientSeed || null }, pin ? { 'X-MC-Pin': pin } : {})
    ),
  mcVoidAbsent: (sessionId: number, roundNo: number, reason: string, pin?: string) =>
    request<RoundDto>(
      `/api/v1/mc/sessions/${sessionId}/rounds/${roundNo}/void-absent`,
      jsonInit('POST', { reason }, pin ? { 'X-MC-Pin': pin } : {})
    ),

  // Admin
  adminBranches: () => request<Branch[]>('/api/v1/admin/branches'),
  adminCreateBranch: (name: string) => request<Branch>('/api/v1/admin/branches', jsonInit('POST', { name })),
  adminSessions: (branchId?: number) =>
    request<AdminSession[]>(`/api/v1/admin/sessions${branchId ? `?branch_id=${branchId}` : ''}`),
  adminCreateSession: (input: SessionFormInput) =>
    request<AdminSession>('/api/v1/admin/sessions', jsonInit('POST', input)),
  adminUpdateSession: (sessionId: number, input: SessionFormInput) =>
    request<AdminSession>(`/api/v1/admin/sessions/${sessionId}`, jsonInit('PUT', input)),
  adminDeleteSession: (sessionId: number, password: string) =>
    request<{ deleted: boolean }>(`/api/v1/admin/sessions/${sessionId}/delete`, jsonInit('POST', { password })),
  adminSetPartyFilter: (sessionId: number, excludeMaternityRemote: boolean) =>
    request<AdminSession>(
      `/api/v1/admin/sessions/${sessionId}/party-filter`,
      jsonInit('PATCH', { exclude_maternity_remote: excludeMaternityRemote })
    ),
  adminImportExcel: (sessionId: number, file: File, branchName: string, replace: boolean) => {
    const form = new FormData();
    form.append('file', file);
    if (branchName.trim()) {
      form.append('branch_name', branchName.trim());
    }

    if (replace) {
      form.append('replace', 'true');
    }

    return request<ExcelImportResult>(`/api/v1/admin/sessions/${sessionId}/import-excel`, {
      method: 'POST',
      body: form,
    });
  },
  adminParticipants: (sessionId: number) =>
    request<ParticipantListResponse>(`/api/v1/admin/sessions/${sessionId}/participants`),
  adminUpdateEligibility: (sessionId: number, participantId: number, eligible: boolean) =>
    request<Participant>(
      `/api/v1/admin/sessions/${sessionId}/participants/${participantId}/eligibility`,
      jsonInit('PATCH', { eligible })
    ),
  adminLockSession: (sessionId: number) =>
    request<AdminSession>(`/api/v1/admin/sessions/${sessionId}/lock`, { method: 'POST' }),
  adminFinishSession: (sessionId: number, password: string) =>
    request<AdminSession>(`/api/v1/admin/sessions/${sessionId}/finish`, jsonInit('POST', { password })),
  adminRotatePin: (sessionId: number) =>
    request<AdminSession>(`/api/v1/admin/sessions/${sessionId}/rotate-pin`, { method: 'POST' }),
  adminSimulate: (sessionId: number, iterations: number) =>
    request<SimulationResult>(`/api/v1/admin/sessions/${sessionId}/simulate`, jsonInit('POST', { iterations })),
};

export function formatTicketNumbers(nums: number[] | undefined, fallbackCount?: number): string {
  if (nums && nums.length > 0) {
    return nums.map((n) => `#${n}`).join(', ');
  }

  return fallbackCount && fallbackCount > 0 ? `${fallbackCount}` : '—';
}

export function formatYyyyMmDd(raw: string | null | undefined): string {
  if (!raw || raw.length !== 8) {
    return '—';
  }

  return `${raw.slice(6, 8)}/${raw.slice(4, 6)}/${raw.slice(0, 4)}`;
}

export function yyyyMmDdToInput(raw: string | null | undefined): string {
  if (!raw || raw.length !== 8) {
    return '2026-12-31';
  }

  return `${raw.slice(0, 4)}-${raw.slice(4, 6)}-${raw.slice(6, 8)}`;
}

export function generateClientSeed(): string {
  const bytes = new Uint8Array(10);
  crypto.getRandomValues(bytes);
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `mc-${Date.now()}-${hex}`;
}

export const SESSION_STATUS_META: Record<string, { label: string; color: string }> = {
  DRAFT: { label: 'Nháp (chưa khóa)', color: 'default' },
  LOCKED: { label: 'Đã chốt khóa', color: 'gold' },
  RUNNING: { label: 'Đang quay', color: 'volcano' },
  FINISHED: { label: 'Đã kết thúc', color: 'green' },
};

export const PARTICIPANT_STATUS_META: Record<string, { label: string; color: string }> = {
  ELIGIBLE: { label: 'Đủ điều kiện', color: 'blue' },
  EXCLUDED: { label: 'Loại trừ', color: 'default' },
  WON: { label: 'Đã trúng', color: 'green' },
  ABSENT: { label: 'Vắng mặt', color: 'orange' },
};
