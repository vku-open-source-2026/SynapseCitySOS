// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useProductCopy } from "../lib/product-copy";
import { Link } from "@tanstack/react-router";

const Footer = () => {
  const uiCopy = useProductCopy();
    return (
        <footer className="mx-0 my-0 h-64 mt-10 flex flex-col items-center justify-center max-lg:h-auto bg-white">
            <hr className="border-t border-[#bdbac0] w-full max-w-5xl mx-auto" />
            <div className="flex h-44 items-center justify-between px-10 w-full max-w-4xl mx-auto max-lg:flex-col max-lg:h-auto max-lg:items-start max-lg:my-6">
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {uiCopy("Khám phá")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <Link
                            to="/map"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("Bản đồ nguy cơ")}
                        </Link>
                        <Link
                            to="/docs"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("Tài liệu API")}
                        </Link>
                    </div>
                </div>
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {uiCopy("Dự án")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <Link
                            to="/about"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("Giới thiệu")}
                        </Link>
                        <a
                            href="https://github.com/vku-open-source-2026/SynapseCitySOS"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("GitHub")}
                        </a>
                    </div>
                </div>
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {uiCopy("Đóng góp")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <a
                            href="https://contribution.synapsecity.sbs/"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("Gửi dữ liệu")}
                        </a>
                        <a
                            href="https://github.com/vku-open-source-2026/SynapseCitySOS/issues"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("Báo lỗi")}
                        </a>
                    </div>
                </div>
                <div className="flex flex-col items-start max-lg:my-2">
                    <p className="mb-4 text-sm font-semibold uppercase text-[#4c5664]">
                        {uiCopy("Giấy phép")}
                    </p>
                    <div className="flex flex-col space-y-3">
                        <a
                            href="https://github.com/vku-open-source-2026/SynapseCitySOS/blob/main/LICENSE"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("Apache 2.0 (Mã nguồn)")}
                        </a>
                        <a
                            href="https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/"
                            target="_blank"
                            rel="noopener noreferrer"
                            className="text-sm text-[#6C7580] flex w-fit items-center space-x-2 capitalize hover:underline"
                        >
                            {uiCopy("OGL (Dữ liệu)")}
                        </a>
                    </div>
                </div>
            </div>
            <div className="flex flex-col items-center mb-6">
                <p className="text-sm text-[#6C7580]">
                    {uiCopy("© SynapseCity SOS 2026. Mã nguồn theo giấy phép")}{" "}
                    <a
                        href="https://github.com/vku-open-source-2026/SynapseCitySOS/blob/main/LICENSE"
                        target="_blank"
                        rel="noopener noreferrer"
                        className="text-blue-500 hover:underline"
                    >
                        {uiCopy("Apache 2.0")}
                    </a>
                    {uiCopy(". Dữ liệu theo giấy phép")}{" "}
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
                <p className="mt-2 text-center text-xs text-[#6C7580]">
                    {uiCopy("Font Awesome Free by Fonticons, Inc. and contributors — CC-BY-4.0 and MIT.")}{" "}
                    <a
                        href="https://github.com/vku-open-source-2026/SynapseCitySOS/blob/main/licenses/THIRD-PARTY-NOTICES.txt"
                        target="_blank"
                        rel="noopener noreferrer"
                        className="text-blue-500 hover:underline"
                    >
                        {uiCopy("Third-party notices")}
                    </a>
                    .
                </p>
            </div>
        </footer>
    );
};

export default Footer;
