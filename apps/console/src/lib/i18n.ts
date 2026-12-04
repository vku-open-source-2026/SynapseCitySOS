// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useSyncExternalStore } from "react";

export type Locale = "vi" | "en";

const STORAGE_KEY = "synapsecity.sos.locale";
const listeners = new Set<() => void>();

function readInitial(): Locale {
    if (typeof window === "undefined") return "vi";
    try {
        const stored = window.localStorage.getItem(STORAGE_KEY);
        if (stored === "vi" || stored === "en") return stored;
        return window.navigator.language?.toLowerCase().startsWith("vi") ? "vi" : "en";
    } catch {
        return "vi";
    }
}

let current: Locale = readInitial();

export function getLocale(): Locale {
    return current;
}

export function setLocale(locale: Locale): void {
    if (locale === current) return;
    current = locale;
    try {
        window.localStorage.setItem(STORAGE_KEY, locale);
    } catch {
        // Private mode/storage denial must not break the UI.
    }
    for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
}

export function useLocale(): Locale {
    return useSyncExternalStore(subscribe, getLocale, () => "vi");
}

const messages = {
    "nav.map": { vi: "Bản đồ nguy cơ", en: "Hazard map" },
    "nav.docs": { vi: "Tài liệu API", en: "API docs" },
    "nav.workspace": { vi: "Không gian làm việc", en: "Workspace" },
    "nav.start": { vi: "Bắt đầu ngay", en: "Get started" },
    "nav.emergency": { vi: "CHỈ HUY KHẨN CẤP", en: "EMERGENCY COMMAND" },
    "nav.openMenu": { vi: "Chuyển đổi menu trên di động", en: "Toggle mobile menu" },
    "nav.closeMenu": { vi: "Đóng menu trên di động", en: "Close mobile menu" },
    "nav.language": { vi: "Ngôn ngữ", en: "Language" },

    "footer.explore": { vi: "Khám phá", en: "Explore" },
    "footer.project": { vi: "Dự án", en: "Project" },
    "footer.contribute": { vi: "Đóng góp", en: "Contribute" },
    "footer.license": { vi: "Giấy phép", en: "License" },
    "footer.map": { vi: "Bản đồ nguy cơ", en: "Hazard map" },
    "footer.docs": { vi: "Tài liệu API", en: "API docs" },
    "footer.about": { vi: "Giới thiệu", en: "About" },
    "footer.sendData": { vi: "Gửi dữ liệu", en: "Contribute data" },
    "footer.report": { vi: "Báo lỗi", en: "Report an issue" },
    "footer.apache": { vi: "Apache 2.0 (Mã nguồn)", en: "Apache 2.0 (source)" },
    "footer.ogl": { vi: "OGL (Dữ liệu)", en: "OGL (data)" },
    "footer.copyright": {
        vi: "© SynapseCity SOS 2026. Mã nguồn theo giấy phép",
        en: "© SynapseCity SOS 2026. Source licensed under",
    },
    "footer.dataLicense": { vi: ". Dữ liệu theo giấy phép", en: ". Data licensed under" },

    "home.badge": { vi: "Điều hành khẩn cấp", en: "Emergency operations" },
    "home.titleA": { vi: "Ứng phó thiên tai", en: "Disaster response" },
    "home.titleB": { vi: "nhanh và có tổ chức", en: "fast and coordinated" },
    "home.intro": {
        vi: "SynapseCity SOS hợp nhất cảnh báo thiên tai, sự kiện khẩn cấp, kế hoạch ứng phó (EOP), điều phối nguồn lực, SITREP và báo cáo sau sự kiện trong một trung tâm chỉ huy duy nhất.",
        en: "SynapseCity SOS unifies hazard warnings, emergency events, emergency operations plans (EOP), resource dispatch, SITREP and after-action reporting in one command centre.",
    },
    "home.workspaceCta": { vi: "Vào không gian làm việc", en: "Open workspace" },
    "home.mapCta": { vi: "Bản đồ nguy cơ", en: "Hazard map" },
    "home.apkCta": { vi: "Tải APK Android", en: "Download Android APK" },
    "home.opsTitle": { vi: "Tình hình vận hành", en: "Operational picture" },
    "home.opsUpdated": { vi: "CẬP NHẬT", en: "LIVE" },
    "home.statEvents": { vi: "Sự kiện đang xử lý", en: "Active events" },
    "home.statHazards": { vi: "Cảnh báo đang hoạt động", en: "Active hazards" },
    "home.statCritical": { vi: "Cảnh báo nghiêm trọng", en: "Critical hazards" },
    "home.statsNote": {
        vi: "Số liệu lấy trực tiếp từ API sự kiện khẩn cấp và cảnh báo thiên tai của SOS.",
        en: "Live counts from the SOS emergency-event and hazard APIs.",
    },
    "home.capabilitiesTitle": { vi: "Năng lực điều hành khẩn cấp", en: "Emergency operations capabilities" },
    "home.capabilitiesIntro": {
        vi: "Từ chuẩn bị, ứng phó đến phục hồi — tất cả trong một luồng nghiệp vụ.",
        en: "From preparedness through response to recovery — one operational flow.",
    },
    "cap.hazard.title": { vi: "Cảnh báo thiên tai", en: "Hazard warnings" },
    "cap.hazard.body": {
        vi: "Theo dõi lũ, bão, sạt lở và dữ liệu VNDMS đã nhập trên bản đồ nguy cơ công khai.",
        en: "Track floods, storms, landslides and ingested VNDMS data on the public hazard map.",
    },
    "cap.hazard.cta": { vi: "Mở bản đồ nguy cơ", en: "Open hazard map" },
    "cap.event.title": { vi: "Sự kiện khẩn cấp", en: "Emergency events" },
    "cap.event.body": {
        vi: "Tiếp nhận, phân loại và theo dõi sự kiện khẩn cấp theo mức độ và vòng đời xử lý.",
        en: "Intake, classify and track emergency events by severity and lifecycle.",
    },
    "cap.event.cta": { vi: "Vào không gian làm việc", en: "Open workspace" },
    "cap.eop.title": { vi: "Kế hoạch ứng phó (EOP)", en: "Emergency operations plan (EOP)" },
    "cap.eop.body": {
        vi: "Tạo bản nháp EOP từ mẫu nghiệp vụ, duyệt, xuất bản và sinh nhiệm vụ điều phối.",
        en: "Draft an EOP from an operational template, approve, publish and generate dispatch work.",
    },
    "cap.eop.cta": { vi: "Mở không gian làm việc", en: "Open workspace" },
    "cap.dispatch.title": { vi: "Điều phối & nguồn lực", en: "Dispatch & resources" },
    "cap.dispatch.body": {
        vi: "Phân công đơn vị ứng cứu, tối ưu lệnh điều phối và theo dõi trạng thái triển khai.",
        en: "Assign response units, optimise dispatch orders and track deployment state.",
    },
    "cap.dispatch.cta": { vi: "Mở không gian làm việc", en: "Open workspace" },
    "cap.sitrep.title": { vi: "SITREP trong sự kiện", en: "In-event SITREP" },
    "cap.sitrep.body": {
        vi: "Cập nhật tình hình hiện trường, delta báo cáo và tín hiệu vận hành trong suốt sự kiện.",
        en: "Update the field picture, reporting deltas and operational signals throughout an event.",
    },
    "cap.sitrep.cta": { vi: "Mở không gian làm việc", en: "Open workspace" },
    "cap.aar.title": { vi: "Báo cáo sau sự kiện (AAR)", en: "After-action report (AAR)" },
    "cap.aar.body": {
        vi: "Tổng hợp KPI từ sự kiện/điều phối/SITREP, bài học kinh nghiệm và xuất bản after-action report.",
        en: "Aggregate event, dispatch and SITREP KPIs, capture lessons and publish an after-action report.",
    },
    "cap.aar.cta": { vi: "Mở không gian làm việc", en: "Open workspace" },
    "home.publicBadge": { vi: "Dành cho người dân", en: "For the public" },
    "home.publicTitleA": { vi: "Bản đồ cảnh báo thiên tai", en: "Public disaster warning map" },
    "home.publicTitleB": { vi: "công khai", en: "open to everyone" },
    "home.publicIntro": {
        vi: "Theo dõi mưa, gió, lũ và mực nước từ dữ liệu VNDMS đã nhập, xem các chiến dịch cứu hộ đang diễn ra và tìm nơi trú ẩn gần nhất.",
        en: "Follow rain, wind, floods and water levels from ingested VNDMS data, see active rescue operations and find the nearest shelter.",
    },
    "home.publicMapCta": { vi: "Mở bản đồ nguy cơ", en: "Open hazard map" },
    "home.call114": { vi: "Gọi 114", en: "Call 114" },
    "home.publicListTitle": { vi: "Trên bản đồ công khai", en: "On the public map" },
    "home.publicItem1": { vi: "Cảnh báo lũ, bão, sạt lở và động đất", en: "Flood, storm, landslide and earthquake warnings" },
    "home.publicItem2": { vi: "Lọc theo mức độ nghiêm trọng và vị trí gần bạn", en: "Filter by severity and proximity" },
    "home.publicItem3": { vi: "Vị trí các chiến dịch cứu hộ đang triển khai", en: "Locations of active rescue operations" },
    "home.publicItem4": { vi: "Chỉ đường tới nơi trú ẩn và đầu mối hỗ trợ", en: "Directions to shelters and support points" },
    "home.ctaTitle": { vi: "Sẵn sàng cho mùa mưa bão", en: "Ready for the storm season" },
    "home.ctaIntro": {
        vi: "Bắt đầu từ bảng chuẩn bị, chuyển sang điều phối khi thiên tai xảy ra và khép lại bằng báo cáo sau sự kiện.",
        en: "Start on the preparedness board, move to dispatch when disaster strikes, and close with an after-action report.",
    },
    "home.ctaWorkspace": { vi: "Mở không gian làm việc", en: "Open workspace" },
    "map.headerTitle": { vi: "Cảnh báo thiên tai khu vực của bạn", en: "Hazard warnings in your area" },
    "map.headerSubtitle": { vi: "Cập nhật công khai · Dành cho người dân", en: "Public updates · For residents" },
    "map.alerts": { vi: "cảnh báo", en: "alerts" },
    "map.locate": { vi: "Vị trí tôi", en: "My location" },
    "map.locateTitle": { vi: "Xác định vị trí của tôi", en: "Locate me" },
    "map.callFire": { vi: "Gọi cứu hỏa khẩn cấp", en: "Call emergency fire services" },
    "map.refresh": { vi: "Làm mới", en: "Refresh" },
    "map.all": { vi: "Tất cả", en: "All" },
    "map.critical": { vi: "Nghiêm trọng", en: "Critical" },
    "map.near": { vi: "Gần tôi", en: "Near me" },
    "map.loading": { vi: "Đang tải...", en: "Loading..." },
    "map.campaigns": { vi: "chiến dịch", en: "operations" },
    "map.warnings": { vi: "cảnh báo", en: "warnings" },
    "map.dataUnavailable": { vi: "Dữ liệu cảnh báo không khả dụng.", en: "Hazard data is unavailable." },
    "map.dataUnavailableBody": {
        vi: "Không thể xác minh khu vực an toàn. Hãy gọi 114 nếu tính mạng bị đe dọa.",
        en: "The safe area cannot be verified. Call 114 if life is at risk.",
    },
    "about.titlePrefix": { vi: "Về", en: "About" },
    "about.subtitle": {
        vi: "Nền tảng điều hành khẩn cấp mã nguồn mở: chuẩn bị, ứng phó và phục hồi sau thiên tai.",
        en: "An open-source emergency operations platform for preparedness, response and recovery.",
    },
    "about.missionTitle": { vi: "Sứ mệnh của chúng tôi", en: "Our mission" },
    "about.missionBody1": {
        vi: "SynapseCity SOS giúp chính quyền địa phương và các đội ứng cứu theo dõi thiên tai, điều hành sự kiện khẩn cấp và phối hợp nguồn lực cứu hộ trên một nền tảng duy nhất.",
        en: "SynapseCity SOS helps local authorities and response teams track hazards, run emergency events and coordinate rescue resources on one platform.",
    },
    "about.missionBody2": {
        vi: "Chúng tôi cung cấp cảnh báo lũ, bão, sạt lở và dữ liệu VNDMS đã nhập, kế hoạch ứng phó (EOP), điều phối cứu hộ, SITREP và báo cáo sau sự kiện — được phát triển theo các chuẩn mở để đảm bảo minh bạch và dễ tiếp cận.",
        en: "We provide flood, storm and landslide warnings with ingested VNDMS data, emergency operations plans (EOP), rescue dispatch, SITREP and after-action reporting — built on open standards for transparency and accessibility.",
    },
    "about.featuresTitle": { vi: "Tính năng", en: "Features" },
    "about.feature1": { vi: "Bản đồ cảnh báo thiên tai công khai", en: "Public disaster warning map" },
    "about.feature2": { vi: "Sự kiện khẩn cấp & kế hoạch EOP", en: "Emergency events & EOP" },
    "about.feature3": { vi: "Điều phối nguồn lực cứu hộ", en: "Rescue resource dispatch" },
    "about.feature4": { vi: "SITREP & báo cáo sau sự kiện (AAR)", en: "SITREP & after-action reports (AAR)" },
    "about.teamTitle": { vi: "Đội ngũ", en: "Team" },
    "about.teamSubtitle": { vi: "Các bạn sinh viên VKU đam mê mã nguồn mở", en: "VKU students passionate about open source" },
    "about.partnersTitle": { vi: "Đơn vị đồng hành", en: "Partners" },
    "about.partnersSubtitle": { vi: "Nhận được sự ủng hộ từ các tổ chức tin tưởng vào mã nguồn mở", en: "Supported by organisations that believe in open source" },

    "home.ctaDocs": { vi: "Đọc tài liệu API", en: "Read the API docs" },
} as const;

export type MessageKey = keyof typeof messages;

export function tr(locale: Locale, key: MessageKey): string {
    return messages[key][locale];
}
