import React, { createContext, useContext, useMemo, useState } from 'react';
import { Select } from 'antd';
import { GlobalOutlined } from '@ant-design/icons';

export type Locale = 'vi' | 'zh-TW';

const STORAGE_KEY = 'ld_lang';

const MESSAGES = {
  vi: {
    // Common
    appTitle: 'Quay Số Tất Niên',
    stage: 'Sân khấu',
    mc: 'MC',
    lookup: 'Tra cứu',
    admin: 'Quản trị',
    logout: 'Thoát',
    save: 'Lưu',
    cancel: 'Hủy',
    close: 'Đóng',
    delete: 'Xóa',
    edit: 'Sửa',
    add: 'Thêm',
    copied: 'Đã sao chép {label}.',
    genericError: 'Có lỗi xảy ra.',
    employeeUnit: 'NV',

    // Status
    statusDraft: 'Nháp (chưa khóa)',
    statusLocked: 'Đã chốt khóa',
    statusRunning: 'Đang quay',
    statusFinished: 'Đã kết thúc',
    partEligible: 'Đủ điều kiện',
    partExcluded: 'Loại trừ',
    partWon: 'Đã trúng',
    partAbsent: 'Vắng mặt',

    // Auth & Setup
    setupTitle: 'Khởi tạo Quay Số Tất Niên',
    setupSubtitle: 'Chọn cơ sở dữ liệu lưu trữ và tạo tài khoản quản trị đầu tiên',
    loginSubtitle: 'Đăng nhập để quản lý chi nhánh, import Excel và mở điều khiển',
    stepDatabase: 'Cơ sở dữ liệu',
    stepAdminAccount: 'Tài khoản Admin',
    envLockedDb: 'Database đang được cố định bởi biến môi trường ({backend}).',
    sqliteDefault: 'SQLite (Mặc định)',
    sqliteDesc: 'Chạy gọn 1 file nội bộ, không cần cài đặt DB server.',
    pgDesc: 'Lưu dữ liệu trên PostgreSQL (bảng `ld_*`).',
    mssqlDesc: 'Lưu dữ liệu trên SQL Server (bảng `ld_*`).',
    sqlitePathLabel: 'Đường dẫn file SQLite',
    pgHostLabel: 'Host / IP PostgreSQL',
    mssqlHostLabel: 'Host / IP SQL Server',
    hostRequired: 'Nhập địa chỉ host/IP',
    portLabel: 'Port',
    portRequired: 'Nhập port',
    dbNameLabel: 'Tên Database',
    dbNameRequired: 'Nhập tên database',
    usernameLabel: 'Username',
    usernameRequired: 'Nhập username',
    passwordLabel: 'Password',
    sslmodeLabel: 'Chế độ SSL (sslmode)',
    sslPrefer: 'Prefer (mặc định — dùng TLS nếu server hỗ trợ)',
    sslRequire: 'Require (bắt buộc TLS)',
    sslDisable: 'Disable (không TLS, mạng nội bộ)',
    encryptLabel: 'Mã hóa TLS (Encrypt)',
    encryptRequired: 'Required (bật TLS)',
    encryptNotSupported: 'Not Supported (SQL cũ)',
    encryptOff: 'Off (không TLS)',
    trustCertLabel: 'Tin cậy chứng chỉ tự ký (Trust Cert)',
    testConnect: 'Kiểm tra kết nối',
    continueBtn: 'Tiếp tục',
    connectOk: 'Kết nối cơ sở dữ liệu thành công',
    connectFail: 'Không kết nối được cơ sở dữ liệu',
    connectFailDesc: 'Vui lòng kiểm tra lại cấu hình.',
    saveDbFail: 'Không lưu được cấu hình database.',
    dbAlreadySetup: 'Database này đã có tài khoản quản trị',
    dbAlreadySetupDesc: 'Bấm Đăng nhập để sử dụng dữ liệu hiện có.',
    goToLogin: 'Đi tới đăng nhập',
    loginUsernameLabel: 'Tên đăng nhập',
    loginUsernameRequired: 'Vui lòng nhập tên đăng nhập',
    minChars: 'Tối thiểu {n} ký tự',
    loginPasswordLabel: 'Mật khẩu',
    loginPasswordRequired: 'Vui lòng nhập mật khẩu',
    createAndStart: 'Tạo tài khoản & Bắt đầu',
    loginBtn: 'Đăng nhập',
    backToDb: 'Quay lại chọn database',
    stageScreenLink: 'Màn hình sân khấu',
    mcRemoteLink: 'Điều khiển MC',
    lookupOddsLink: 'Tra cứu tỉ lệ trúng',

    // Admin Dashboard
    adminHeading: 'Quản trị phiên quay theo chi nhánh',
    adminSubheading: 'Mỗi phiên import danh sách Excel (có cột Số phiếu, Công tác, Thai sản, Ở xa), chốt danh sách sẽ tự xáo trộn mã phiếu.',
    createBranchBtn: 'Tạo chi nhánh',
    createSessionBtn: 'Tạo phiên quay',
    sessionListTitle: 'Danh sách phiên quay',
    filterByBranch: 'Lọc theo chi nhánh',
    noSessions: 'Chưa có phiên quay nào',
    branchLabel: 'Chi nhánh',
    cutoffShort: 'Chốt',
    ticketsUnit: 'phiếu',
    selectSessionEmpty: 'Hãy tạo hoặc chọn một phiên quay ở bên trái để bắt đầu.',
    cutoffDateLabel: 'Ngày chốt',
    everyYearsBonus: 'Mỗi {n} năm +1 phiếu',
    maxTicketsLabel: 'Trần',
    unlimited: 'Không giới hạn',
    minMonthsLabel: 'Tối thiểu',
    monthsUnit: 'tháng',
    excelFileLabel: 'File Excel',
    importExcel: 'Import Excel',
    reimportExcel: 'Import lại Excel',
    lockConfirmTitle: 'Chốt khóa phiên quay?',
    lockConfirmDesc: 'Sau khi khóa sẽ tự động xáo trộn mã phiếu ngẫu nhiên cho từng người và không thể sửa danh sách.',
    lockBtn: 'Chốt & Khóa phiếu',
    deleteSessionConfirm: 'Xóa phiên quay này?',
    deleteSessionDesc: 'Toàn bộ danh sách nhân viên và lịch sử quay của phiên này sẽ bị xóa vĩnh viễn.',
    confirmPwdTitleDelete: 'Xác nhận mật khẩu để xóa phiên quay',
    confirmPwdTitleFinish: 'Xác nhận mật khẩu để kết thúc phiên quay',
    confirmPwdDescDelete: 'Hành động này sẽ xóa vĩnh viễn phiên "{name}" cùng toàn bộ dữ liệu. Vui lòng nhập mật khẩu Admin để xác nhận.',
    confirmPwdDescFinish: 'Sau khi kết thúc phiên "{name}" sẽ không thể quay tiếp. Vui lòng nhập mật khẩu Admin để xác nhận.',
    confirmPwdPlaceholder: 'Nhập mật khẩu tài khoản Admin',
    confirmPwdRequired: 'Vui lòng nhập mật khẩu xác nhận.',
    partyFilterLabel: 'Tạm loại nghỉ thai sản & ở xa (quay trong tiệc)',
    partyFilterOnHint: 'Đang tạm loại {n} nhân viên thai sản / ở xa (chỉ bốc thăm ngoài tiệc). Nhân viên công tác vẫn tham gia.',
    partyFilterOffHint: 'Đang bao gồm cả {n} nhân viên thai sản / ở xa trong vòng quay (bốc thăm ngoài tiệc).',
    partyFilterUpdatedOn: 'Đã tạm loại nhân viên nghỉ thai sản & ở xa khỏi vòng quay.',
    partyFilterUpdatedOff: 'Đã đưa nhân viên nghỉ thai sản & ở xa trở lại vòng quay.',
    flagBusinessTrip: 'Công tác',
    flagMaternity: 'Thai sản',
    flagRemote: 'Ở xa',
    statMaternityRemote: 'Thai sản / Ở xa',
    statBusinessTrip: 'Đi công tác',
    colFlags: 'Phân loại',
    colTicketNumbers: 'Mã phiếu',
    filterBusinessTrip: 'Đi công tác ({n})',
    filterMaternityRemote: 'Thai sản / Ở xa ({n})',
    tierLabelTickets: '{n} phiếu',
    deleteDraftConfirm: 'Xóa phiên quay nháp này?',
    mcPinBtn: 'Mã PIN MC',
    openMc: 'Mở MC',
    openLed: 'Mở Màn LED',
    finishConfirm: 'Kết thúc phiên quay?',
    finishBtn: 'Kết thúc',
    importedCount: 'Nhân viên đã import',
    eligibleCount: 'Đủ điều kiện',
    totalTickets: 'Tổng số phiếu',
    missingHireDate: 'Thiếu ngày nhận việc',
    tierDistTitle: 'Phân bổ xác suất theo số phiếu',
    tierPeopleTickets: '{people} người · {tickets} phiếu',
    tierShare: '{percent}% cơ hội nhóm',
    exportTickets: 'Xuất Excel bảng phiếu',
    exportWinners: 'Xuất Excel kết quả',
    simulateBtn: 'Mô phỏng',
    simResultTitle: 'Kết quả mô phỏng {n} lượt',
    simGroupCol: 'Nhóm phiếu',
    simEmpCol: 'Số NV',
    simTicketsCol: 'Số phiếu',
    simWinsCol: 'Số lần trúng',
    simExpectedCol: 'Lý thuyết (%)',
    simActualCol: 'Thực tế (%)',
    simDiffCol: 'Chênh lệch',
    participantsTitle: 'Danh sách nhân viên',
    filterStatusPlaceholder: 'Lọc trạng thái',
    filterAll: 'Tất cả ({n})',
    filterEligible: 'Đủ điều kiện ({n})',
    filterWon: 'Đã trúng ({n})',
    filterRemoved: 'Đã bị bỏ ra ({n})',
    filterExcluded: 'Loại trừ ({n})',
    filterAbsent: 'Vắng mặt ({n})',
    searchPlaceholder: 'Tìm MSNV / Họ tên / Tiếng Hoa / Bộ phận',
    colCode: 'MSNV',
    colName: 'Họ tên',
    colChineseName: 'Tên tiếng Hoa',
    colDept: 'Bộ phận',
    colHireDate: 'Ngày nhận việc',
    colSeniority: 'Thâm niên',
    yearsUnit: '{n} năm',
    colTickets: 'Phiếu',
    colRange: 'Dải mã',
    colStatus: 'Trạng thái',
    colJoin: 'Tham gia',

    // Admin Modals & Messages
    branchModalTitle: 'Quản lý & Tạo chi nhánh',
    branchInputPlaceholder: 'VD: Bình Dương, Hà Nội, TP.HCM...',
    branchExistingHint: 'Chi nhánh hiện có (bấm để lọc phiên quay):',
    noBranches: 'Chưa có chi nhánh nào',
    branchNameRequired: 'Vui lòng nhập tên chi nhánh.',
    branchExists: 'Chi nhánh "{name}" đã có sẵn.',
    branchCreated: 'Đã tạo chi nhánh "{name}".',
    branchCreateFail: 'Tạo chi nhánh thất bại.',
    sessionEditTitle: 'Cập nhật phiên quay',
    sessionCreateTitle: 'Tạo phiên quay mới',
    sessionNameLabel: 'Tên phiên quay',
    sessionNameRequired: 'Nhập tên phiên quay',
    sessionNamePlaceholder: 'Tất niên 2026 - Nhà máy Bình Dương',
    sessionBranchLabel: 'Chi nhánh (chọn sẵn hoặc gõ tên chi nhánh mới)',
    sessionBranchRequired: 'Chọn hoặc nhập tên chi nhánh',
    sessionBranchPlaceholder: 'VD: Bình Dương',
    sessionCutoffLabel: 'Ngày chốt thâm niên',
    sessionCutoffRequired: 'Chọn ngày chốt',
    yearsBonusLabel: 'Số năm +1 phiếu',
    maxTicketsInputLabel: 'Trần phiếu (0 = ∞)',
    minMonthsInputLabel: 'Tối thiểu (tháng)',
    sessionUpdated: 'Đã cập nhật phiên quay.',
    sessionCreated: 'Đã tạo phiên quay mới.',
    sessionCreatedCloned: 'Đã tạo phiên quay mới và sao chép danh sách nhân viên.',
    sourceSessionLabel: 'Lấy danh sách Excel từ phiên cũ (tùy chọn)',
    sourceSessionPlaceholder: 'Không chọn — sẽ import Excel sau',
    saveFail: 'Lưu thất bại.',
    sessionDeleted: 'Đã xóa phiên quay.',
    deleteFail: 'Xóa thất bại.',
    importModalTitle: 'Import danh sách nhân viên từ Excel',
    importSubmitText: 'Thực hiện Import',
    importBranchLabel: 'Chi nhánh cho phiên này (gõ tên mới nếu chưa có)',
    importDragText: 'Kéo thả hoặc bấm để chọn file Excel (.xlsx / .xls)',
    importDragHint: 'Tự nhận cột MSNV, Số phiếu (bắt buộc), Bộ phận (cột B), Họ tên, Tên tiếng Hoa, Công tác / Thai sản / Ở xa (đánh dấu x).',
    importReplaceLabel: 'Ghi đè danh sách đã import trước đó ({file})',
    importReportSummary: 'Đã import {count} nhân viên.',
    importSelectFile: 'Vui lòng chọn file Excel (.xlsx / .xls).',
    importSuccess: 'Đã import {count} nhân viên.',
    importFail: 'Import thất bại.',
    updateFail: 'Cập nhật thất bại.',
    lockSuccess: 'Đã chốt khóa danh sách phiên quay.',
    lockFail: 'Không thể chốt khóa.',
    finishSuccess: 'Đã kết thúc phiên quay.',
    finishFail: 'Không thể kết thúc.',
    rotatePinSuccess: 'Đã tạo mã PIN MC mới.',
    rotatePinFail: 'Lỗi đổi PIN.',
    simulateFail: 'Không mô phỏng được.',
    pinModalTitle: 'Chia sẻ điều khiển MC & Màn hình LED',
    pinLabel: 'Mã PIN cho MC',
    pinCopyLabel: 'mã PIN',
    rotatePinBtn: 'Đổi mã',
    mcLinkLabel: 'Link điện thoại MC',
    mcLinkCopyLabel: 'link MC',
    ledLinkLabel: 'Link màn hình LED',
    ledLinkCopyLabel: 'link LED',
    lookupLinkLabel: 'Link tra cứu (QR)',
    lookupLinkCopyLabel: 'link tra cứu',
    mcQrHint: 'Quét QR bằng điện thoại MC để mở thẳng phiên này',
    pinRotatedMsg: 'Mã PIN (OTP) đã được đổi. Vui lòng nhập mã mới để tiếp tục quay.',
    roleSuperAdmin: 'Admin tổng',
    roleBranchAdmin: 'Admin chi nhánh',
    manageUsersBtn: 'Tài khoản',
    usersModalTitle: 'Quản lý tài khoản quản trị',
    userCreateTitle: 'Tạo tài khoản mới',
    userRoleLabel: 'Vai trò',
    userBranchLabel: 'Chi nhánh quản lý',
    userBranchPlaceholder: 'Chọn chi nhánh cố định',
    userBranchRequired: 'Vui lòng chọn chi nhánh cho Admin chi nhánh.',
    userCreated: 'Đã tạo tài khoản "{name}".',
    userCreateFail: 'Không tạo được tài khoản.',
    userResetPwdBtn: 'Đổi MK',
    userResetPwdTitle: 'Đặt lại mật khẩu cho "{name}"',
    userResetPwdPlaceholder: 'Nhập mật khẩu mới (tối thiểu 6 ký tự)',
    userPwdUpdated: 'Đã đổi mật khẩu.',
    userDeleteConfirm: 'Xóa tài khoản "{name}"?',
    userDeleted: 'Đã xóa tài khoản.',
    userAllBranches: 'Tất cả chi nhánh',
    branchScopeHint: 'Tài khoản chỉ quản lý chi nhánh: {branch}',

    // MC Remote
    mcTitle: 'Điều khiển MC',
    selectSessionLabel: 'Chọn phiên quay',
    enterPinTitle: 'Nhập mã PIN điều khiển',
    enterPinDesc: 'Lấy mã PIN 6 số từ màn hình Quản trị (hoặc đăng nhập Admin).',
    unlockBtn: 'Mở khóa điều khiển',
    remainingLabel: 'Số lượt quay còn lại',
    ticketsLeftLabel: 'Số phiếu còn lại',
    draftAlertTitle: 'Phiên quay đang ở trạng thái Nháp',
    draftAlertDesc: 'Vui lòng nhờ Quản trị viên chốt khóa danh sách phiếu trước khi bắt đầu quay.',
    finishedAlertTitle: 'Phiên quay đã kết thúc',
    finishedAlertDesc: 'Tổng cộng {count} người đã trúng thưởng.',
    winnerRoundLabel: 'Người trúng lượt #{round}',
    voidedAlert: 'Lượt #{round} đã hủy do vắng mặt ({name}).',
    prepareNextBtn: 'CHUẨN BỊ LƯỢT MỚI',
    noTicketsLeft: 'ĐÃ HẾT PHIẾU',
    voidAbsentTitle: 'Xác nhận hủy do vắng mặt?',
    voidAbsentDesc: 'Nhân viên này sẽ bị loại khỏi các lượt quay tiếp theo.',
    voidAbsentOk: 'Hủy & Quay lại',
    mcBusinessTripTag: 'ĐANG CÔNG TÁC',
    mcBusinessTripCannotVoid: 'Nhân viên đang đi công tác — không được phép hủy lượt trúng.',
    voidAbsentBtn: 'Vắng mặt — Hủy & Quay lại',
    absentReason: 'Vắng mặt',
    roundReadyTitle: 'Lượt #{round} đã sẵn sàng',
    roundReadyDesc: 'Bấm nút bên dưới để bắt đầu quay trên màn hình LED.',
    startDrawBtn: 'BẮT ĐẦU QUAY',
    confirmStartTitle: 'Xác nhận bắt đầu quay?',
    confirmStartDesc: 'Màn hình LED sẽ quay số và tự động chốt kết quả sau {sec} giây (còn {people} nhân viên · {tickets} phiếu).',
    confirmStartOk: 'Xác nhận quay',
    spinDurationLabel: 'Thời gian quay tự dừng',
    secondsUnit: '{n} giây',
    spinningCountdown: 'Đang quay lượt #{round} — tự động ra kết quả sau {sec}s...',
    spinningRevealing: 'Đang chốt kết quả lượt #{round}...',
    forceRevealBtn: 'Chốt kết quả ngay',
    spinningAlert: 'Màn hình LED đang quay lượt #{round}...',
    stopDrawBtn: 'DỪNG & CHỐT KẾT QUẢ',
    loadSessionFail: 'Không tải được phiên quay.',
    connError: 'Lỗi kết nối.',
    invalidPin: 'Mã PIN không đúng.',
    actionFail: 'Thao tác thất bại.',

    // Lookup
    lookupTopTitle: 'Tra cứu tỉ lệ trúng thưởng',
    lookupHeading: 'Tra cứu phiếu & tỉ lệ trúng',
    lookupSubheading: 'Nhập MSNV để xem mã phiếu và tỉ lệ trúng ở lượt quay tiếp theo.',
    lookupNoSession: 'Chưa có phiên quay nào đang mở.',
    lookupSessionPlaceholder: 'Chọn phiên quay / chi nhánh',
    lookupCodePlaceholder: 'Nhập MSNV (VD: 01050023)',
    lookupBtn: 'Tra cứu',
    lookupFail: 'Không tra cứu được.',
    lookupNotFound: 'Không tìm thấy MSNV trong phiên quay này.',
    lookupNotFoundDesc: 'Chi nhánh {branch} hiện có {count} nhân viên đủ điều kiện.',
    lookupWonTitle: 'Chúc mừng bạn đã trúng thưởng!',
    lookupTicketNo: 'Phiếu #{no}',
    lookupRoundNo: 'Lượt quay #{no}',
    lookupOddsHeading: 'Tỉ lệ trúng ở lượt quay tiếp theo',
    lookupOddsSub: '({mine} phiếu của bạn / {total} phiếu còn lại)',
    lookupHireDate: 'Nhận việc',
    lookupSeniority: 'Thâm niên',
    lookupRange: 'Mã phiếu của bạn',
    lookupPausedInParty: 'Hiện đang tạm loại khỏi vòng quay trong tiệc (áp dụng cho lượt bốc thăm ngoài tiệc).',
  },
  'zh-TW': {
    // Common
    appTitle: '歲末尾牙抽獎',
    stage: '大螢幕',
    mc: '主持人',
    lookup: '查詢',
    admin: '後台管理',
    logout: '登出',
    save: '儲存',
    cancel: '取消',
    close: '關閉',
    delete: '刪除',
    edit: '編輯',
    add: '新增',
    copied: '已複製 {label}。',
    genericError: '發生錯誤。',
    employeeUnit: '人',

    // Status
    statusDraft: '草稿（未鎖定）',
    statusLocked: '已鎖定',
    statusRunning: '抽獎中',
    statusFinished: '已結束',
    partEligible: '符合資格',
    partExcluded: '排除',
    partWon: '已中獎',
    partAbsent: '缺席',

    // Auth & Setup
    setupTitle: '初始化歲末尾牙抽獎',
    setupSubtitle: '選擇資料庫並建立第一個管理員帳號',
    loginSubtitle: '登入以管理分公司、匯入 Excel 並開啟控制面板',
    stepDatabase: '資料庫設定',
    stepAdminAccount: '管理員帳號',
    envLockedDb: '資料庫已由環境變數鎖定（{backend}）。',
    sqliteDefault: 'SQLite（預設）',
    sqliteDesc: '單一本地檔案即可執行，無需安裝資料庫伺服器。',
    pgDesc: '儲存於 PostgreSQL（資料表 `ld_*`）。',
    mssqlDesc: '儲存於 SQL Server（資料表 `ld_*`）。',
    sqlitePathLabel: 'SQLite 檔案路徑',
    pgHostLabel: 'PostgreSQL 主機 / IP',
    mssqlHostLabel: 'SQL Server 主機 / IP',
    hostRequired: '請輸入主機位址 / IP',
    portLabel: '連接埠 (Port)',
    portRequired: '請輸入連接埠',
    dbNameLabel: '資料庫名稱',
    dbNameRequired: '請輸入資料庫名稱',
    usernameLabel: '帳號',
    usernameRequired: '請輸入帳號',
    passwordLabel: '密碼',
    sslmodeLabel: 'SSL 模式 (sslmode)',
    sslPrefer: 'Prefer（預設 — 伺服器支援時使用 TLS）',
    sslRequire: 'Require（強制使用 TLS）',
    sslDisable: 'Disable（不使用 TLS，內部網路）',
    encryptLabel: 'TLS 加密 (Encrypt)',
    encryptRequired: 'Required（啟用 TLS）',
    encryptNotSupported: 'Not Supported（舊版 SQL）',
    encryptOff: 'Off（關閉 TLS）',
    trustCertLabel: '信任自簽憑證 (Trust Cert)',
    testConnect: '測試連線',
    continueBtn: '繼續',
    connectOk: '資料庫連線成功',
    connectFail: '無法連線至資料庫',
    connectFailDesc: '請檢查連線設定。',
    saveDbFail: '無法儲存資料庫設定。',
    dbAlreadySetup: '此資料庫已有管理員帳號',
    dbAlreadySetupDesc: '請點擊登入以使用現有資料。',
    goToLogin: '前往登入',
    loginUsernameLabel: '登入帳號',
    loginUsernameRequired: '請輸入登入帳號',
    minChars: '至少 {n} 個字元',
    loginPasswordLabel: '密碼',
    loginPasswordRequired: '請輸入密碼',
    createAndStart: '建立帳號並開始',
    loginBtn: '登入',
    backToDb: '返回資料庫設定',
    stageScreenLink: '舞台大螢幕',
    mcRemoteLink: '主持人遙控',
    lookupOddsLink: '查詢中獎機率',

    // Admin Dashboard
    adminHeading: '分公司抽獎場次管理',
    adminSubheading: '每個場次匯入 Excel 名單（含籤數、出差、產假、遠端欄位），鎖定後將自動打亂籤號。',
    createBranchBtn: '新增分公司',
    createSessionBtn: '建立場次',
    sessionListTitle: '抽獎場次列表',
    filterByBranch: '依分公司篩選',
    noSessions: '尚無任何場次',
    branchLabel: '分公司',
    cutoffShort: '基準日',
    ticketsUnit: '張',
    selectSessionEmpty: '請在左側建立或選擇一個抽獎場次開始操作。',
    cutoffDateLabel: '年資基準日',
    everyYearsBonus: '每 {n} 年 +1 張籤',
    maxTicketsLabel: '上限',
    unlimited: '無上限',
    minMonthsLabel: '最低門檻',
    monthsUnit: '個月',
    excelFileLabel: 'Excel 檔案',
    importExcel: '匯入 Excel',
    reimportExcel: '重新匯入 Excel',
    lockConfirmTitle: '確認鎖定此抽獎場次？',
    lockConfirmDesc: '鎖定後將隨機打亂並分配每位員工的籤號，無法再修改名單。',
    lockBtn: '鎖定名單與籤號',
    deleteSessionConfirm: '確認刪除此抽獎場次？',
    deleteSessionDesc: '此場次的所有員工名單與抽獎紀錄將被永久刪除。',
    confirmPwdTitleDelete: '請輸入密碼以確認刪除場次',
    confirmPwdTitleFinish: '請輸入密碼以確認結束場次',
    confirmPwdDescDelete: '此操作將永久刪除「{name}」及其所有資料。請輸入管理員密碼確認。',
    confirmPwdDescFinish: '結束「{name}」後將無法繼續抽獎。請輸入管理員密碼確認。',
    confirmPwdPlaceholder: '請輸入管理員密碼',
    confirmPwdRequired: '請輸入確認密碼。',
    partyFilterLabel: '暫時排除產假與遠端員工（現場抽獎）',
    partyFilterOnHint: '目前已暫時排除 {n} 位產假／遠端員工（僅參與場外抽獎）。出差員工仍正常參與。',
    partyFilterOffHint: '目前包含 {n} 位產假／遠端員工在抽獎名單內（場外抽獎）。',
    partyFilterUpdatedOn: '已暫時排除產假與遠端員工。',
    partyFilterUpdatedOff: '已將產假與遠端員工重新加入抽獎名單。',
    flagBusinessTrip: '出差',
    flagMaternity: '產假',
    flagRemote: '遠端',
    statMaternityRemote: '產假 / 遠端',
    statBusinessTrip: '出差中',
    colFlags: '類別',
    colTicketNumbers: '籤號',
    filterBusinessTrip: '出差中 ({n})',
    filterMaternityRemote: '產假 / 遠端 ({n})',
    tierLabelTickets: '{n} 張籤',
    deleteDraftConfirm: '確認刪除此草稿場次？',
    mcPinBtn: '主持人 PIN',
    openMc: '開啟主持人',
    openLed: '開啟大螢幕',
    finishConfirm: '確認結束此抽獎場次？',
    finishBtn: '結束場次',
    importedCount: '已匯入人數',
    eligibleCount: '符合資格',
    totalTickets: '總籤數',
    missingHireDate: '缺少到職日',
    tierDistTitle: '依籤數分組機率分佈',
    tierPeopleTickets: '{people} 人 · {tickets} 張籤',
    tierShare: '組別占比 {percent}%',
    exportTickets: '匯出籤表 Excel',
    exportWinners: '匯出中獎 Excel',
    simulateBtn: '模擬測試',
    simResultTitle: '模擬 {n} 次結果',
    simGroupCol: '籤數組別',
    simEmpCol: '人數',
    simTicketsCol: '總籤數',
    simWinsCol: '模擬中獎數',
    simExpectedCol: '理論 (%)',
    simActualCol: '實際 (%)',
    simDiffCol: '差異',
    participantsTitle: '員工名單',
    filterStatusPlaceholder: '篩選狀態',
    filterAll: '全部 ({n})',
    filterEligible: '符合資格 ({n})',
    filterWon: '已中獎 ({n})',
    filterRemoved: '已移除 ({n})',
    filterExcluded: '排除 ({n})',
    filterAbsent: '缺席 ({n})',
    searchPlaceholder: '搜尋工號 / 姓名 / 中文名 / 部門',
    colCode: '工號',
    colName: '姓名',
    colChineseName: '中文姓名',
    colDept: '部門',
    colHireDate: '到職日',
    colSeniority: '年資',
    yearsUnit: '{n} 年',
    colTickets: '籤數',
    colRange: '籤號區間',
    colStatus: '狀態',
    colJoin: '參加',

    // Admin Modals & Messages
    branchModalTitle: '管理與新增分公司',
    branchInputPlaceholder: '例：平陽、河內、胡志明...',
    branchExistingHint: '現有分公司（點擊篩選場次）：',
    noBranches: '尚無分公司',
    branchNameRequired: '請輸入分公司名稱。',
    branchExists: '分公司「{name}」已存在。',
    branchCreated: '已新增分公司「{name}」。',
    branchCreateFail: '新增分公司失敗。',
    sessionEditTitle: '更新抽獎場次',
    sessionCreateTitle: '建立新抽獎場次',
    sessionNameLabel: '場次名稱',
    sessionNameRequired: '請輸入場次名稱',
    sessionNamePlaceholder: '2026 尾牙抽獎 - 平陽廠',
    sessionBranchLabel: '分公司（選擇現有或輸入新名稱）',
    sessionBranchRequired: '請選擇或輸入分公司名稱',
    sessionBranchPlaceholder: '例：平陽',
    sessionCutoffLabel: '年資計算基準日',
    sessionCutoffRequired: '請選擇基準日',
    yearsBonusLabel: '每幾年 +1 張',
    maxTicketsInputLabel: '籤數上限 (0 = ∞)',
    minMonthsInputLabel: '最低年資 (月)',
    sessionUpdated: '已更新抽獎場次。',
    sessionCreated: '已建立新場次。',
    sessionCreatedCloned: '已建立新場次並複製員工名單。',
    sourceSessionLabel: '沿用既有場次的 Excel 名單（選填）',
    sourceSessionPlaceholder: '不沿用 — 稍後自行匯入 Excel',
    saveFail: '儲存失敗。',
    sessionDeleted: '已刪除場次。',
    deleteFail: '刪除失敗。',
    importModalTitle: '從 Excel 匯入員工名單',
    importSubmitText: '開始匯入',
    importBranchLabel: '此場次分公司（無則輸入新名稱）',
    importDragText: '拖曳或點擊選擇 Excel 檔案（.xlsx / .xls）',
    importDragHint: '自動辨識工號、籤數（必填）、部門（B 欄）、姓名、中文姓名、出差／產假／遠端（標記 x）。',
    importReplaceLabel: '覆蓋先前匯入的名單（{file}）',
    importReportSummary: '已匯入 {count} 位員工。',
    importSelectFile: '請選擇 Excel 檔案（.xlsx / .xls）。',
    importSuccess: '已匯入 {count} 位員工。',
    importFail: '匯入失敗。',
    updateFail: '更新失敗。',
    lockSuccess: '已鎖定抽獎場次名單。',
    lockFail: '無法鎖定場次。',
    finishSuccess: '已結束抽獎場次。',
    finishFail: '無法結束場次。',
    rotatePinSuccess: '已產生新的主持人 PIN 碼。',
    rotatePinFail: '更換 PIN 碼失敗。',
    simulateFail: '無法執行模擬。',
    pinModalTitle: '分享主持人遙控與大螢幕連結',
    pinLabel: '主持人 PIN 碼',
    pinCopyLabel: 'PIN 碼',
    rotatePinBtn: '更換',
    mcLinkLabel: '主持人手機連結',
    mcLinkCopyLabel: '主持人連結',
    ledLinkLabel: '大螢幕連結',
    ledLinkCopyLabel: '大螢幕連結',
    lookupLinkLabel: '查詢連結 (QR)',
    lookupLinkCopyLabel: '查詢連結',
    mcQrHint: '請主持人用手機掃描 QR 直接開啟此場次',
    pinRotatedMsg: 'PIN 碼已更換，請輸入新的 PIN 碼以繼續抽獎。',
    roleSuperAdmin: '總管理員',
    roleBranchAdmin: '分公司管理員',
    manageUsersBtn: '帳號管理',
    usersModalTitle: '管理員帳號管理',
    userCreateTitle: '建立新帳號',
    userRoleLabel: '角色',
    userBranchLabel: '負責分公司',
    userBranchPlaceholder: '選擇固定分公司',
    userBranchRequired: '請為分公司管理員選擇分公司。',
    userCreated: '已建立帳號「{name}」。',
    userCreateFail: '建立帳號失敗。',
    userResetPwdBtn: '重設密碼',
    userResetPwdTitle: '重設「{name}」的密碼',
    userResetPwdPlaceholder: '請輸入新密碼（至少 6 碼）',
    userPwdUpdated: '已更新密碼。',
    userDeleteConfirm: '確定刪除帳號「{name}」？',
    userDeleted: '已刪除帳號。',
    userAllBranches: '所有分公司',
    branchScopeHint: '此帳號僅管理分公司：{branch}',

    // MC Remote
    mcTitle: '主持人遙控',
    selectSessionLabel: '選擇抽獎場次',
    enterPinTitle: '請輸入控制 PIN 碼',
    enterPinDesc: '請向管理員取得 6 位數 PIN 碼（或登入後台）。',
    unlockBtn: '解鎖控制',
    remainingLabel: '剩餘抽獎次數',
    ticketsLeftLabel: '剩餘籤數',
    draftAlertTitle: '此場次仍為草稿狀態',
    draftAlertDesc: '請先由管理員鎖定名單與籤號後再開始抽獎。',
    finishedAlertTitle: '抽獎場次已結束',
    finishedAlertDesc: '共抽出 {count} 位中獎者。',
    winnerRoundLabel: '第 {round} 輪中獎者',
    voidedAlert: '第 {round} 輪已因缺席作廢（{name}）。',
    prepareNextBtn: '準備下一輪',
    noTicketsLeft: '已無剩餘籤數',
    voidAbsentTitle: '確認因缺席作廢？',
    voidAbsentDesc: '此員工將從後續抽獎輪次中移除。',
    voidAbsentOk: '作廢並重抽',
    mcBusinessTripTag: '出差中',
    mcBusinessTripCannotVoid: '此員工目前出差中 — 不可因缺席作廢中獎資格。',
    voidAbsentBtn: '缺席 — 作廢並重抽',
    absentReason: '缺席',
    roundReadyTitle: '第 {round} 輪已準備就緒',
    roundReadyDesc: '請點擊下方按鈕在大螢幕上開始抽獎。',
    startDrawBtn: '開始抽獎',
    confirmStartTitle: '確認開始抽獎？',
    confirmStartDesc: '大螢幕將開始抽獎並於 {sec} 秒後自動揭曉結果（目前剩餘 {people} 人 · {tickets} 張籤）。',
    confirmStartOk: '確認開始',
    spinDurationLabel: '自動開獎秒數',
    secondsUnit: '{n} 秒',
    spinningCountdown: '第 {round} 輪抽獎中 — {sec} 秒後自動揭曉...',
    spinningRevealing: '正在揭曉第 {round} 輪結果...',
    forceRevealBtn: '立即揭曉結果',
    spinningAlert: '大螢幕正在抽第 {round} 輪...',
    stopDrawBtn: '停止並揭曉結果',
    loadSessionFail: '無法載入場次資料。',
    connError: '連線錯誤。',
    invalidPin: 'PIN 碼錯誤。',
    actionFail: '操作失敗。',

    // Lookup
    lookupTopTitle: '查詢中獎機率',
    lookupHeading: '查詢籤數與中獎機率',
    lookupSubheading: '輸入工號即可查看您的籤號與下一輪中獎機率。',
    lookupNoSession: '目前尚無開啟的抽獎場次。',
    lookupSessionPlaceholder: '選擇場次 / 分公司',
    lookupCodePlaceholder: '請輸入工號（例：01050023）',
    lookupBtn: '查詢',
    lookupFail: '無法查詢。',
    lookupNotFound: '在此場次找不到該工號。',
    lookupNotFoundDesc: '{branch} 目前有 {count} 位符合資格的員工。',
    lookupWonTitle: '恭喜您已中獎！',
    lookupTicketNo: '籤號 #{no}',
    lookupRoundNo: '第 {no} 輪',
    lookupOddsHeading: '下一輪中獎機率',
    lookupOddsSub: '（您的 {mine} 張籤 / 剩餘 {total} 張籤）',
    lookupHireDate: '到職日',
    lookupSeniority: '年資',
    lookupRange: '您的籤號',
    lookupPausedInParty: '目前在現場抽獎輪次中暫時排除（適用場外抽獎）。',
  },
} as const;

export type MessageKey = keyof typeof MESSAGES.vi;

interface I18nContextValue {
  locale: Locale;
  setLocale: (next: Locale) => void;
  t: (key: MessageKey, vars?: Record<string, string | number>) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

function readInitialLocale(): Locale {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === 'zh-TW' || saved === 'vi') {
      return saved;
    }
  } catch {
    // ignore storage errors
  }

  return 'vi';
}

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [locale, setLocaleState] = useState<Locale>(readInitialLocale);

  const setLocale = (next: Locale) => {
    setLocaleState(next);
    try {
      localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // ignore storage errors
    }
  };

  const value = useMemo<I18nContextValue>(
    () => ({
      locale,
      setLocale,
      t: (key, vars) => {
        let text: string = MESSAGES[locale][key] ?? MESSAGES.vi[key];
        if (vars) {
          for (const [k, v] of Object.entries(vars)) {
            text = text.replace(new RegExp(`\\{${k}\\}`, 'g'), String(v));
          }
        }

        return text;
      },
    }),
    [locale]
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    throw new Error('useI18n must be used within I18nProvider');
  }

  return ctx;
}

const FlagVn: React.FC = () => (
  <svg
    width="18"
    height="13"
    viewBox="0 0 18 13"
    aria-hidden="true"
    style={{ borderRadius: 2, flexShrink: 0, boxShadow: '0 0 0 0.5px rgba(0,0,0,0.14)' }}
  >
    <rect width="18" height="13" fill="#da251d" />
    <polygon
      fill="#ffde00"
      points="9,2.4 10.05,5.6 13.4,5.6 10.68,7.58 11.72,10.78 9,8.8 6.28,10.78 7.32,7.58 4.6,5.6 7.95,5.6"
    />
  </svg>
);

const FlagTw: React.FC = () => (
  <svg
    width="18"
    height="13"
    viewBox="0 0 18 13"
    aria-hidden="true"
    style={{ borderRadius: 2, flexShrink: 0, boxShadow: '0 0 0 0.5px rgba(0,0,0,0.14)' }}
  >
    <rect width="18" height="13" fill="#fe0000" />
    <rect width="9" height="6.5" fill="#000095" />
    <polygon
      fill="#ffffff"
      points="4.5,1.15 4.95,2.3 6.1,1.85 5.45,2.95 6.65,3.25 5.45,3.55 6.1,4.65 4.95,4.2 4.5,5.35 4.05,4.2 2.9,4.65 3.55,3.55 2.35,3.25 3.55,2.95 2.9,1.85 4.05,2.3"
    />
    <circle cx="4.5" cy="3.25" r="1.2" fill="#000095" />
    <circle cx="4.5" cy="3.25" r="0.92" fill="#ffffff" />
  </svg>
);

const LangOption: React.FC<{ flag: React.ReactNode; label: string }> = ({ flag, label }) => (
  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, lineHeight: 1 }}>
    {flag}
    <span>{label}</span>
  </span>
);

export const LanguageSelect: React.FC<{ size?: 'small' | 'middle' }> = ({ size = 'small' }) => {
  const { locale, setLocale } = useI18n();
  return (
    <Select<Locale>
      size={size}
      value={locale}
      onChange={setLocale}
      suffixIcon={<GlobalOutlined />}
      style={{ minWidth: 132 }}
      options={[
        { value: 'vi', label: <LangOption flag={<FlagVn />} label="Tiếng Việt" /> },
        { value: 'zh-TW', label: <LangOption flag={<FlagTw />} label="繁體中文" /> },
      ]}
    />
  );
};

export function getSessionStatusMeta(locale: Locale): Record<string, { label: string; color: string }> {
  const d = MESSAGES[locale];
  return {
    DRAFT: { label: d.statusDraft, color: 'default' },
    LOCKED: { label: d.statusLocked, color: 'gold' },
    RUNNING: { label: d.statusRunning, color: 'volcano' },
    FINISHED: { label: d.statusFinished, color: 'green' },
  };
}

export function getParticipantStatusMeta(locale: Locale): Record<string, { label: string; color: string }> {
  const d = MESSAGES[locale];
  return {
    ELIGIBLE: { label: d.partEligible, color: 'blue' },
    EXCLUDED: { label: d.partExcluded, color: 'default' },
    WON: { label: d.partWon, color: 'green' },
    ABSENT: { label: d.partAbsent, color: 'orange' },
  };
}
