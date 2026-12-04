// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { describe, expect, it } from "vitest";
import { getLocale, tr } from "./i18n";

describe("public console bilingual dictionary", () => {
    it("has Vietnamese and English copy for the public shell", () => {
        for (const key of [
            "nav.map",
            "nav.docs",
            "nav.workspace",
            "footer.explore",
            "home.badge",
            "home.intro",
            "home.publicItem1",
            "home.ctaTitle",
        ] as const) {
            expect(tr("vi", key).trim().length).toBeGreaterThan(0);
            expect(tr("en", key).trim().length).toBeGreaterThan(0);
        }
        expect(tr("en", "nav.map")).not.toBe(tr("vi", "nav.map"));
    });

    it("falls back to Vietnamese outside a browser", () => {
        expect(getLocale()).toBe("vi");
    });
});
