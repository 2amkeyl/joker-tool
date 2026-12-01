<div align="center">

<img src="assets/icon.png" alt="Joker" width="120" />

# Joker Tool

Ứng dụng Windows viết bằng Rust + egui, giao diện tiếng Việt.

[![Release](https://img.shields.io/github/v/release/2amkeyl/joker-tool?style=flat-square&color=e82036&v=2)](https://github.com/2amkeyl/Joker-Tool/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/2amkeyl/joker-tool/total?style=flat-square&color=e82036&v=2)](https://github.com/2amkeyl/Joker-Tool/releases)

</div>

## Tính năng

| Tab | Mô tả |
| --- | --- |
| **Cày Quest** | Tự động cày quest Discord |
| **Buff Badge** | Giả lập giờ chơi + số game để mở khoá Badge |
| **HypeSquad** | Đổi / gỡ nhà HypeSquad |

---

## Tải về

1. Mở trang **[Releases](https://github.com/2amkeyl/joker-tool/releases/latest)**.
2. Ở mục Assets, bấm tải file **`JokerTool.exe`**.
3. Mở **`JokerTool.exe`**.

Link tải trực tiếp bản mới nhất:

```
https://github.com/2amkeyl/Joker-Tool/releases/latest/download/JokerTool.exe
```

## Yêu cầu

- Windows 10 hoặc 11 (64-bit).
- Một tài khoản Discord và User Token của tài khoản đó.

## Lần đầu mở app

Windows có thể hiện cảnh báo **"Windows protected your PC"**.
Bấm **More info** → **Run anyway**.

## Sử dụng

1. Dán token vào ô **Discord Token** → bấm **Kiểm tra**. Nếu hợp lệ, app hiện tên và avatar của bạn.
2. Bấm **Lưu** nếu muốn nhớ token cho lần sau.
3. Chọn tab (Cày Quest / Buff Badge / HypeSquad) rồi bấm nút bắt đầu.
4. Theo dõi tiến độ ở khung giữa và **Nhật ký hoạt động** bên dưới.
5. Đóng app = dừng mọi tác vụ.

**Hàng đợi quest**: các quest đã chọn được cày theo thứ tự trong khung *Hàng đợi cày*. Đổi thứ tự bằng cách kéo thả, bấm nút lên/xuống ở cuối mỗi hàng, hoặc chọn hàng (phím `Tab`) rồi nhấn `Alt` + phím mũi tên lên/xuống. Các thẻ và nút đều có nhãn cho trình đọc màn hình (Narrator).

**Nhật ký**: nút **Lưu** xuất toàn bộ nhật ký ra file `.txt` kèm thông tin phiên bản và hệ điều hành. Nút **Sao chép** và file xuất đều đã che token, ID, email, tên tài khoản và đường dẫn người dùng, nên có thể gửi kèm khi báo lỗi.

**Token hết hạn**: nếu Discord trả lỗi 401 (token hết hạn hoặc bị thu hồi), app dừng tác vụ, tự đăng xuất, xoá token đã lưu và báo rõ lý do (kể cả bằng thông báo Windows khi cửa sổ không được mở nếu bạn bật tuỳ chọn thông báo).

## Lỗi thường gặp

| Lỗi | Cách xử lý |
| --- | --- |
| Token không hợp lệ | Token sai hoặc đã hết hạn, lấy lại token mới |
| App tự đăng xuất, báo token bị từ chối | Discord trả 401: token đã hết hạn hoặc bị thu hồi, đăng nhập lại bằng token mới |
| Bị Cloudflare chặn (403) | Thử lại sau vài phút hoặc đổi mạng |
| Rate limit (429) | Đợi 5–10 phút rồi thử lại |
| Đứng ở "Đang xác thực" | Kiểm tra mạng, thử tắt VPN |

---

## Dữ liệu lưu ở đâu

Cấu hình, thống kê và nhật ký nằm trong thư mục dữ liệu của app (mở bằng *Cài đặt → Ứng dụng → Mở thư mục*). Đặt biến môi trường `JOKER_TOOL_DATA_DIR` để chọn thư mục khác, ví dụ để chạy bản portable. Các bài test của dự án dùng biến này để không bao giờ ghi vào dữ liệu thật của bạn.

## Cập nhật tự động và chữ ký

App chỉ **tự cài** bản mới khi file `JokerTool.exe` có chữ ký ed25519 hợp lệ (`JokerTool.exe.sig`, đính kèm ở mỗi release). Chữ ký gắn với đúng số phiên bản và mã SHA-256 của file, nên không thể tráo file hay gắn nhãn một bản cũ thành bản mới. Thiếu khoá, thiếu chữ ký hoặc chữ ký sai đều bị từ chối và app báo lỗi; bạn vẫn có thể tải thủ công ở trang Releases.

Kiểm tra nguồn gốc bản build (không bắt buộc): `gh attestation verify JokerTool.exe --repo 2amkeyl/joker-tool`.

### Dành cho người phát hành: bật ký bản cập nhật (làm một lần)

Cho đến khi làm các bước này, `UPDATE_PUBLIC_KEY` trong `src/updater.rs` còn trống nên tính năng tự cài đặt bị tắt, và workflow phát hành sẽ **từ chối đăng bản chưa ký**.

1. Sinh cặp khoá trên máy của bạn: `pip install cryptography` rồi `python tools/gen_signing_key.py`.
2. Dán giá trị **PRIVATE** vào GitHub: *Settings → Secrets and variables → Actions → New repository secret*, tên `UPDATE_SIGNING_KEY`. Không commit và không gửi cho ai; hãy sao lưu trong trình quản lý mật khẩu. Mất khoá này thì các bản đã cài không thể tự cập nhật nữa.
3. Dán giá trị **PUBLIC** vào hằng `UPDATE_PUBLIC_KEY` trong `src/updater.rs`, rồi commit.
4. Đẩy tag `vX.Y.Z` khớp với `version` trong `Cargo.toml`. Workflow sẽ test, build, ký (script từ chối ký nếu khoá bí mật không khớp khoá công khai trong mã nguồn), tạo attestation rồi đăng release kèm `JokerTool.exe.sig`.

Bản đã cài trước khi có chữ ký vẫn cập nhật được lên bản ký đầu tiên bằng cơ chế cũ; từ bản đó trở đi mọi cập nhật đều được xác minh. Nên đặt secret trong một *Environment* có bước duyệt thủ công nếu bạn muốn thêm một lớp bảo vệ.

## Phát triển

```
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

CI (`.github/workflows/ci.yml`) chạy hai lệnh trên cho mỗi push và pull request trên Windows; `audit.yml` chạy `cargo audit` hằng tuần và khi `Cargo.lock` đổi; Dependabot cập nhật các action đang được ghim theo SHA. Bộ test bao gồm các test dựng giao diện không cần cửa sổ, kiểm tra thao tác chuột/bàn phím, cây truy cập (AccessKit) và việc mọi ký tự trong bản dịch đều có trong font.

## Cảnh báo

- Việc dùng User Token để tự động hoá tài khoản **vi phạm Điều khoản dịch vụ của Discord**. Tài khoản có thể bị khoá hoặc ban.
- Nếu vẫn dùng, hãy dùng **tài khoản phụ**, không dùng tài khoản chính.
- Không chia sẻ token hay file `config.json` cho bất kỳ ai.
- Bạn tự chịu hoàn toàn trách nhiệm về rủi ro khi sử dụng. Dự án này không liên kết với Discord.

## Giấy phép

Mã nguồn được phát hành theo giấy phép **MIT**, xem file [LICENSE](LICENSE).
