# Cầu nối CLI cho Red Dead Redemption 2 (`cong_cu/rdr2/rdr2_tool.exe`)

App **Việt Hóa** gọi `cong_cu\rdr2\rdr2_tool.exe` theo 2 lệnh chuẩn sau:

1. **Trích xuất toàn bộ `.yldb` từ các file `.rpf` của game ra `.yldb.xml`:**
   ```text
   rdr2_tool.exe extract-yldb "<thu_muc_game>" "<thu_muc_xuat_xml>"
   ```
   - Đọc khóa giải mã RPF8 từ `RDR2.exe` trong `<thu_muc_game>`.
   - Xuất các file `.yldb` (ưu tiên `update_*.rpf` đè lên gốc) thành `<thu_muc_xuat_xml>\<duong_dan_tuong_doi>.yldb.xml` theo chuẩn XML `<Item key="0x...">...</Item>`.

2. **Đóng gói lại `.yldb.xml` đã dịch thành `.yldb` để nạp qua Lenny's Mod Loader:**
   ```text
   rdr2_tool.exe pack-yldb "<thu_muc_xml_da_dich>" "<thu_muc_lml_replace>"
   ```
   - Ghi các file `.yldb` tương ứng vào `<thu_muc_lml_replace>\<duong_dan_tuong_doi>.yldb`.

## Thư mục Font tiếng Việt (`cong_cu/rdr2/fonts/`)
- Nếu có file font `.gfx` / `.ytd` đã vẽ đủ dấu tiếng Việt cho RDR2, đặt đúng cấu trúc thư mục tương đối bên trong `cong_cu\rdr2\fonts\`.
- Khi bấm **Cài vào game (có dấu)**, app sẽ tự chép vào `lml\VietHoa\replace\` và ghi vào `install.xml`.
- Nếu chưa có font Việt hóa, hãy dùng nút **Cài (không dấu)** để tránh lỗi ô vuông trong game.
