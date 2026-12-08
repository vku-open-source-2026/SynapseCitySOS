# Diễn tập điều phối nguồn lực với SynapseCity SOS

Bộ dữ liệu tái hiện một bản tin lũ quét, sạt lở ở Lâm Đồng do NCHMF phát.
Mười tám sự kiện ở ba giai đoạn, 90 nguồn lực, 12 kế hoạch, 60 nhiệm vụ,
36 bản tin tình huống (SITREP) và 6 báo cáo sau ứng phó đều là mẫu diễn tập.
Kho có 42 lô thuộc 7 loại, gồm nước uống, cơm ăn liền, cháo ăn liền, cá hộp,
bánh dinh dưỡng, gạo và sữa. [Bản tin NCHMF ngày 08/12/2026](https://kttv.gov.vn/kttv/vi-VN/1/tin-canh-bao-lu-quet-sat-lo-dat-sut-lun-dat-do-mua-lu-hoac-dong-chay-tren-khu-vuc-tinh-lam-dong-post56627.html)

## Chuẩn bị workspace quay

```bash
npm run --silent demo:seed > sos-exercise.json
# Truyền ID của một bản tin NCHMF khác nếu muốn đổi tình huống.
npm run --silent demo:seed -- urn:ngsi-ld:HazardAlert:nchmf-cf7e5c9e38c95827
```

Bản JSON có `focusEventId` và sáu bộ dữ liệu SOS với `publish: false`.
Để nhập, dùng một tổ chức diễn tập trên SynapseDX với sáu dataset SOS ở
trạng thái draft và riêng tư. Đặt `SOS_DEMO_DX_URL`, `SOS_DEMO_TENANT` và
`SOS_DEMO_TOKEN` bằng URL, định danh tổ chức và token của quản trị viên diễn tập.
Chuẩn bị ba hồ sơ trình duyệt đã đăng nhập sẵn cho người soạn, người duyệt
và đầu mối hậu cần. Dùng cửa sổ cỡ 1440 × 900 ở mức thu phóng 100% khi quay
bản ngang. Lệnh nhập giữ nguyên các hàng cùng kịch bản đã có.

```bash
npm run --silent demo:seed -- --apply
```

Mở `/workspace?product=sos&section=response-ai&record=<focusEventId>` trên
môi trường diễn tập. Dùng nút **Mở nhóm chat SOS** sau khi duyệt để kiểm tra
trực tiếp quyền truy cập của tài khoản đầu mối.

## Kịch bản quay khoảng ba phút

| Thời gian | Tài khoản | Thao tác |
| --- | --- | --- |
| 00:00–00:25 | Admin soạn | Mở bản tin gốc từ sự kiện mẫu. Cho thấy giờ phát, hạn hiệu lực và giai đoạn **Trước thiên tai**. |
| 00:25–00:50 | Admin soạn | Mở **Kiểm tra nguồn lực sẵn sàng**. Lọc **Thực phẩm và nước uống** để số lượng và đơn vị tồn kho dễ đọc. Chọn **Kích hoạt chiến dịch diễn tập** và dừng ở trạng thái **Trong thiên tai**. |
| 00:50–01:35 | Admin soạn | Nhập tình hình xác minh tại các khu diễn tập, chọn **Soạn kế hoạch ứng phó**. Giữ khung hình ở nguồn lực GRASP gợi ý trước khi đổi. Đổi một lô thực phẩm, giữ khung hình ở dòng **Nguồn lực trước khi chỉnh sửa** và chọn đầu mối trong tổ chức diễn tập. Chọn **Gửi duyệt kế hoạch**. |
| 01:35–02:05 | Admin duyệt | Mở cùng sự kiện trong phiên thứ hai. Đọc nhiệm vụ và phần chỉnh sửa, rồi duyệt. Mở nhóm chat vừa được tạo, cho thấy kế hoạch, đầu mối và bảng gợi ý phân bổ. |
| 02:05–02:35 | Đầu mối | Mở nhóm được thêm tự động, chuyển sang nhiệm vụ và nguồn lực. Nhiệm vụ điều phối được tạo ở trạng thái chờ xử lý. |
| 02:35–03:00 | Admin | Quay lại cùng sự kiện sau khi đã có SITREP diễn tập được xác nhận. Kết thúc ứng phó và cho thấy giai đoạn **Sau thiên tai** cùng số liệu trong bản nháp báo cáo. |

Giữ mỗi cảnh 3–5 giây ở trạng thái đã tải xong, đặc biệt khi đổi nguồn lực
hoặc chuyển tài khoản. Bật chú thích tên vai trò trong phần mềm quay để
người xem theo dõi ai đang thao tác.

## Logic hỗ trợ quyết định

DeepSeek soạn EOP và tách nhiệm vụ từ tình hình, bản tin nguồn và các loại
nguồn lực sẵn sàng. GRASP ghép nhiệm vụ với nguồn lực tương thích, mỗi nhiệm vụ
tối đa một đơn vị nguồn lực và ưu tiên lựa chọn cùng khu vực. Các lô thực phẩm
hiện được đề xuất theo lô. Số lượng tồn kho hiển thị để quản trị viên cân nhắc.
Việc dự báo nhu cầu, chia số lượng từ cùng một lô và định tuyến giao hàng cần
dữ liệu cùng ràng buộc khác.

Đây là luồng LLM kết hợp tối ưu tổ hợp. Quyết định duyệt và danh sách người
được thêm vào nhóm đến từ hai quản trị viên. Có nghiên cứu ứng dụng tối ưu
phân phối hàng cứu trợ trên dữ liệu lũ Alappuzha 2019 và nghiên cứu dùng GRASP
cho bài toán vận chuyển cứu trợ. [Nghiên cứu lũ Alappuzha](https://doi.org/10.1108/JHLSCM-10-2024-0131) · [Nghiên cứu GRASP](https://www.sciencedirect.com/science/article/abs/pii/S0952197615000524)
