// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { Link } from "@tanstack/react-router";
import { tr, useLocale } from "../lib/i18n";

const Footer = () => {
    const locale = useLocale();
    return (
        <footer className="mx-0 my-0 h-64 mt-10 flex flex-col items-center justify-center max-lg:h-auto bg-white">
            <hr className="border-t border-[#bdbac0] w-full max-w-5xl mx-auto" />
            <div className="flex h-44 items-center justify-between px-10 w-full max-w-4xl mx-auto max-lg:flex-col max-lg:h-auto max-lg:items-start max-lg:my-6">
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {tr(locale, "footer.explore")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <Link
                            to="/map"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {tr(locale, "footer.map")}
                        </Link>
                        <Link
                            to="/docs"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {tr(locale, "footer.docs")}
                        </Link>
                    </div>
                </div>
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {tr(locale, "footer.project")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <Link
                            to="/about"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {tr(locale, "footer.about")}
                        </Link>
                        <a
                            href="https://github.com/vku-open-source-2026/SynapseCitySOS"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            GitHub
                        </a>
                    </div>
                </div>
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {tr(locale, "footer.contribute")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <a
                            href="https://contribution.synapsecity.sbs/"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {tr(locale, "footer.sendData")}
                        </a>
                        <a
                            href="https://github.com/vku-open-source-2026/SynapseCitySOS/issues"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {tr(locale, "footer.report")}
                        </a>
                    </div>
                </div>
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {tr(locale, "footer.license")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <a
                            href="https://github.com/vku-open-source-2026/SynapseCitySOS/blob/main/LICENSE"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {tr(locale, "footer.apache")}
                        </a>
                        <a
                            href="https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {tr(locale, "footer.ogl")}
                        </a>
                    </div>
                </div>
            </div>
            <div className="flex flex-col items-center mb-6">
                <p className="text-sm text-[#6C7580]">
                    {tr(locale, "footer.copyright")}{" "}
                    <a
                        href="https://github.com/vku-open-source-2026/SynapseCitySOS/blob/main/LICENSE"
                        target="_blank"
                        rel="noopener noreferrer"
                        className="text-blue-500 hover:underline"
                    >
                        Apache 2.0
                    </a>
                    {tr(locale, "footer.dataLicense")}{" "}
                    <a
                        href="https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/"
                        target="_blank"
                        rel="noopener noreferrer"
                        className="text-blue-500 hover:underline"
                    >
                        OGL
                    </a>
                    .
                </p>
            </div>
        </footer>
    );
};

export default Footer;
