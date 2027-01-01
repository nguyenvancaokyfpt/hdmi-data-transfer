<div align="center">

# HDMI Data

**Gửi file từ máy tính sang điện thoại Android qua dây HDMI, và cho Claude Code dùng mạng điện thoại qua chính dây đó.**

[![Build](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/actions/workflows/build.yml/badge.svg)](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/actions/workflows/build.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) · **Tiếng Việt**

<img src="docs/img/vi/desktop-sending.png" width="420" alt="App Windows đang gửi một file 300 MB">
&nbsp;
<img src="docs/img/vi/android-receiving.png" width="190" alt="App Android đang nhận file">

</div>

Máy tính biến file thành hình ảnh rồi xuất ra cổng HDMI như một màn hình bình thường. Một card thu hình USB đưa
hình đó vào điện thoại, và app Android dựng lại đúng file gốc. Không cần Wi-Fi, Internet hay cáp dữ liệu.

Cũng qua dây đó, [Claude Code trên máy tính dùng được mạng của điện thoại](#claude-code-qua-hdmi).

Đây là dự án nghiên cứu, đã chạy ổn định trên phần cứng ghi ở mục [Kết quả đo](#kết-quả-đo).

## Kết nối

```mermaid
flowchart LR
    PC["<b>Máy tính Windows</b><br/>App HDMI Data<br/>cổng HDMI của card đồ họa"]
    CARD["<b>Card thu hình</b><br/>chip MS2130 hoặc MS2130S"]
    PHONE["<b>Điện thoại Android</b><br/>App HDMI Data"]
    PC -- "HDMI<br/>640×480, 60 Hz" --> CARD
    CARD -- "USB qua đầu OTG<br/>hình thô YUYV, 36,9 MB/s" --> PHONE
    PHONE -. "cấp điện" .-> CARD
```

| Thiết bị | Yêu cầu |
|---|---|
| Máy tính | Windows 10/11 64-bit, một cổng HDMI trống trên card đồ họa, hoặc trên mainboard nếu dùng đồ họa tích hợp |
| Card thu hình | Chip **MacroSilicon MS2130** (USB `345F:2130`), hoặc 🧪 **MS2130S** (USB `345F:2132`, thường bán với tên "4K 60Hz"), xem [Tương thích](#tương-thích). Card MS2109 chỉ có hình nén nên không dùng được |
| Điện thoại | Android 10 trở lên, ARM 64-bit, có OTG. Không cần root |

## Cài đặt và sử dụng

1. Tải bản mới nhất ở trang [Releases](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/releases). File zip có đủ app PC, APK và hướng dẫn có hình.
2. Cài APK, mở app, cho phép quyền Máy ảnh và quyền dùng thiết bị USB. Android xếp card thu hình vào loại máy ảnh USB.
3. Mở app trên máy tính, chờ dòng **Card đã kết nối**, rồi kéo thả một hoặc nhiều file vào.

App điện thoại luôn chờ sẵn, kể cả khi chạy nền hoặc tắt màn hình. Trong Cài đặt có nơi lưu file, chạy nền, giữ màn
hình luôn bật và độ sáng.

Hai app có tiếng Anh và tiếng Việt, chọn trong Cài đặt của từng app. Trước Android 13, app điện thoại theo ngôn ngữ của
máy.

Lần đầu thấy card, app máy tính chuyển màn hình của card sang 640×480 nên các màn hình sẽ đen một lát. Sau đó card giữ
nguyên chế độ này nên không bị lại nữa. Muốn trả card về độ phân giải cũ mỗi khi đóng app, hãy tắt **Giữ card luôn sẵn
sàng** trong Cài đặt.

> [!IMPORTANT]
> Tắt Night light và HDR của Windows. Chúng làm đổi giá trị màu, mà ở đây màu chính là dữ liệu. App điện thoại sẽ báo
> nếu phát hiện tình trạng này.

## Tương thích

**Card thu hình:** MS2130 đã thử thật. MS2130S đang là beta: được thêm theo tài liệu công khai, chưa thử trên card thật. Cần phiên bản mới
hơn 1.2.0-beta.1, vì các bản cũ gửi cho chip này những lệnh có thể làm hỏng bộ nhớ flash của card.

App chạy trên mọi CPU Intel hoặc AMD 64-bit. Điều quyết định là đồ họa nào đang xuất ra cổng HDMI bạn dùng.

| Đồ họa | Gửi file | Claude Code qua HDMI |
|---|---|---|
| NVIDIA | ✅ Đã thử trên RTX 5080 | ✅ Đã thử trên RTX 5080 |
| Intel, Core thế hệ 12 trở lên, Arc | 🧪 Beta | 🧪 Beta |
| AMD Radeon, Ryzen có đồ họa Radeon | 🧪 Beta | 🧪 Beta |
| Intel đời cũ, Windows trên ARM, bộ chuyển USB ra màn hình | 🧪 Chưa thử | ❌ Driver không cho đọc kênh DDC |

🧪 **Beta** nghĩa là viết theo tài liệu công khai của hãng và mới thử với driver giả lập, chưa chạy trên máy thật. Nếu bạn có
máy như vậy, hãy gửi [báo cáo phần cứng](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/issues/new?template=hardware.yml),
kể cả khi mọi thứ chạy tốt. Nút **Cài đặt → Sao chép thông tin** trong app PC lấy sẵn những gì cần gửi. Bản sửa lỗi luôn được
hoan nghênh, xem [CONTRIBUTING.md](CONTRIBUTING.md).

## Claude Code qua HDMI

Máy tính không có mạng vẫn dùng được Claude Code: yêu cầu đi trong hình HDMI sang điện thoại, điện thoại gọi Internet
bằng Wi-Fi hoặc 4G/5G, rồi trả lời **quay về trong chính dây HDMI đó**. Không cần root hay adb.

<div align="center">
<img src="docs/img/vi/desktop-claude.png" width="460" alt="Thẻ Claude trên app máy tính: tốc độ hai chiều, độ trễ và danh sách yêu cầu">
</div>

```mermaid
flowchart LR
    CC["Claude Code"] <-- "HTTP nội bộ<br/>127.0.0.1:8787" --> PC["App máy tính"]
    PC == "hình 640×480" ==> C["Card MS2130"]
    C == "USB" ==> P["App điện thoại"]
    P -. "ghi RAM EDID<br/>khoảng 170 byte/giây" .-> C
    C -. "kênh DDC<br/>máy tính đọc EDID" .-> PC
    P <-- "Wi-Fi hoặc 4G/5G" --> API["api.anthropic.com"]
```

**Đường về nằm ở EDID.** Trong dây HDMI có kênh DDC để máy tính hỏi màn hình "bạn là loại gì". Câu trả lời nằm trong
RAM của card, và điện thoại ghi được vào đó qua USB. Chip chỉ nhận 250 lệnh mỗi giây, mỗi lệnh 1 byte, nên đường này
rất hẹp. Claude Code gửi đi nhiều và nhận về ít, nên vẫn dùng được. App không ghi vào bộ nhớ flash của card, và trả
lại EDID gốc khi bạn tắt.

**Ghép đôi một lần.** Hai máy trao đổi khóa X25519 qua dây rồi cùng hiện mã 6 số để bạn so. Sau đó mọi yêu cầu và trả
lời được mã hóa bằng ChaCha20-Poly1305.

1. Trên máy tính cài sẵn [Claude Code](https://code.claude.com) và đăng nhập.
2. Mở thẻ **Claude**, bật công tắc, so mã rồi xác nhận trên cả hai máy.
3. Bấm **Mở Claude Code…** và chọn thư mục làm việc.

Điện thoại hiện trạng thái, số yêu cầu và dung lượng đã dùng. Trong Cài đặt có thể tắt quyền dùng mạng, hoặc chỉ cho
dùng Wi-Fi hay mạng di động. Có thể gửi file cùng lúc với Claude.

> [!NOTE]
> - Máy tính cần driver đồ họa được hỗ trợ, vì app đọc kênh DDC qua driver. Xem [Tương thích](#tương-thích).
> - Chỉ lời gọi API của Claude Code đi qua HDMI. Đăng nhập, tải trang web, MCP server và lệnh trong terminal vẫn dùng mạng của máy tính.
> - Connector của claude.ai được tắt trong cửa sổ này, vì Claude Code phải gọi thẳng Anthropic để tải chúng.
> - `/usage` không hiện được hạn mức trong cửa sổ này, vì Claude Code phải hỏi thẳng Anthropic. Thay vào đó thẻ **Claude** hiện hạn mức 5 giờ và 7 ngày sau câu trả lời đầu tiên. Cần app điện thoại cùng phiên bản.
> - Trả lời dài sẽ chậm: khoảng 170 byte đã nén mỗi giây.
> - Điện thoại giải mã yêu cầu để gọi API, nên chỉ ghép đôi với điện thoại của bạn.

## Cách gửi file hoạt động

```mermaid
flowchart TB
    subgraph S["Máy tính: phát"]
        F[File] --> H["SHA-256 cả file"]
        F --> R["RaptorQ<br/>sinh luồng gói vô hạn"]
        R --> C["Gói 2048 byte<br/>mã gói + CRC32 + 2040 byte dữ liệu"]
        H --> I["Gói thông tin<br/>tên, cỡ, SHA-256"]
        C --> K["Khung 640×480<br/>1 gói thông tin + 299 gói dữ liệu"]
        I --> K
        K --> G["OpenGL<br/>đổi khung đúng nhịp 60 Hz"]
    end
    subgraph M["Card MS2130, chế độ trong suốt"]
        T["Kênh G → byte 1<br/>Kênh R → byte 2"]
    end
    subgraph P["Điện thoại: nhận"]
        U["Đọc USB trực tiếp<br/>không cần driver"] --> V["Kiểm tra CRC từng gói<br/>bỏ gói hỏng"]
        V --> D["Đủ số gói bất kỳ<br/>→ giải RaptorQ"]
        D --> E["So SHA-256"] --> O[Lưu file]
    end
    G -- HDMI --> T -- USB --> U
```

**Mỗi pixel chở 2 byte nguyên vẹn.** Bình thường card thu hình nén ảnh hoặc chỉnh màu, làm sai dữ liệu. MS2130 có chế
độ trong suốt, bật bằng vài thanh ghi, trả lại đúng giá trị từng pixel. Chọn 640×480 vì ở độ phân giải này HDMI dùng
đủ dải màu 0–255, và 60 khung mỗi giây vừa khít băng thông USB 2.0.

**Không cần gửi lại gói mất.** Hình HDMI chỉ đi một chiều, còn đường về qua EDID quá chậm và tùy vào driver đồ họa. Vì vậy máy tính phát mã
fountain RaptorQ (RFC 6330): nhận đủ *số lượng* gói là dựng lại được file, không quan trọng mất gói nào. Phần dư thường
dưới 0,1%.

**Ba lớp kiểm tra.** CRC32 loại gói hỏng, RaptorQ bù gói mất, SHA-256 xác nhận cả file trước khi lưu.

### Một lượt gửi

```mermaid
sequenceDiagram
    actor U as Người dùng
    participant PC as App máy tính
    participant C as Card MS2130
    participant A as App điện thoại
    A->>C: Mở luồng YUYV, bật chế độ trong suốt
    PC->>C: Chuyển màn hình của card sang 640×480
    Note over C,A: Card bắt lại tín hiệu, khoảng 5 giây (chỉ lần đầu)
    U->>PC: Thả file
    loop 60 khung mỗi giây
        PC->>C: Khung hình (610 KB dữ liệu)
        C->>A: Pixel thô qua USB
        A->>A: Kiểm CRC, gom gói
    end
    A->>A: Dựng file, so SHA-256, lưu
    A-->>U: Thông báo đã nhận
    Note over PC: Phát dư 10% và 2 giây rồi tự dừng
```

### Định dạng khung

Khung thô dài 614.400 byte, chia thành 300 gói liền nhau. Pixel thứ *i* mang byte *2i* ở kênh G và byte *2i + 1* ở kênh R.

| Vị trí trong gói | Nội dung |
|---|---|
| 0–3 | Mã gói RaptorQ (khối, ESI). Gói thông tin dùng `FFFFFFFF` |
| 4–7 | CRC32 của mã gói và dữ liệu, trộn với mã của file |
| 8–2047 | 2040 byte dữ liệu |

Chi tiết nằm ở [`crates/core/src/frame.rs`](crates/core/src/frame.rs).

## Kết quả đo

Đo ngày 29/12/2026 với RTX 5080, card Waveshare HDMI to USB (MS2130) và Galaxy Note 8 chạy LineageOS (Android 14), nối
USB 2.0. Mọi file nhận được đều trùng SHA-256 với bản gốc.

| Phép thử | Kết quả |
|---|---|
| Đọc pixel thô trong 4 giây | 60 khung/giây, 36,9 MB/s, khớp từng byte ở khung đối chiếu |
| File 150 MB | 4,5 giây, 33 MB/s, không có gói hỏng |
| Ba file liên tiếp, lớn nhất 500 MB, điện thoại khóa màn hình | Nhận đủ cả ba |
| File 300 MB trong lúc Claude Code đang chạy | 13,6 giây, 22 MB/s, không có gói hỏng |
| Claude Code hỏi đáp ngắn, gửi 114 KB ngữ cảnh | 12 đến 14 giây |
| Tắt đột ngột app điện thoại giữa lúc Claude trả lời, rồi mở lại | Tự nối lại, trả lời đủ sau 53 giây |

Bản đầu của dự án đi qua ảnh nén MJPEG, 1 bit mỗi pixel, và đạt 6 MB/s trên cùng thiết bị.

## Cấu trúc dự án

```
crates/
  core/        Định dạng khung, RaptorQ, gom file. Dùng chung cho hai app
  link/        Đường hai chiều cho Claude: ghép đôi, mã hóa, gói lên và xuống
  receiver/    Đọc card qua USB, cầu nối JNI cho Android
apps/
  desktop/     App Windows (Rust, gpui-kit)
  android/     App Android (Kotlin, Jetpack Compose)
docs/          Hướng dẫn sử dụng và hình ảnh
scripts/       Đóng gói bản phát hành
```

## Build

Cần [rustup](https://rustup.rs) (phiên bản Rust tự tải theo `rust-toolchain.toml`). App Android cần thêm JDK 21,
Android SDK 37.1, NDK 29.0.14206865 và `cargo install cargo-ndk`.

```powershell
cargo test -p hdmi-data-core -p hdmi-data-link   # test định dạng, fountain code và đường hai chiều
cargo build --release -p hdmi-data              # app Windows
cd apps/android; ./gradlew assembleRelease      # APK
cd ../..; ./scripts/package.ps1                 # gom thành file zip trong dist/
```

### Phát hành

GitHub Actions test và build cả hai app ở mỗi lần push. Để phát hành, sửa `version` trong `Cargo.toml` và
[CHANGELOG.md](CHANGELOG.md) rồi đẩy tag
trùng số đó; file zip, exe và APK sẽ tự đính kèm vào release:

```powershell
git tag v1.2.0
git push origin v1.2.0
```

APK phải ký bằng một khóa cố định thì người dùng mới cập nhật đè lên bản cũ được. Khai báo các secret sau trong repo:
`ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`. Bản release sẽ dừng lại nếu thiếu.

## Giới hạn

- Khi gửi file, máy tính không biết điện thoại đã nhận xong chưa. Kết quả xem trên điện thoại.
- Mỗi file tối đa 1 GB vì app giữ file trong RAM khi nhận. Đã thử tới 500 MB.
- File không được mã hóa: ai thu được tín hiệu HDMI đều đọc được.
- Điện thoại cấp điện cho card nên nhanh hết pin. Dùng lâu nên có hub OTG kèm cổng sạc.

## Ghi nhận

- [hsdaoh](https://github.com/steve-m/hsdaoh) của Steve Markgraf tìm ra các thanh ghi bật chế độ trong suốt của MS2130 và MS2130S. Dự án này tự viết mã riêng dựa trên thông tin đó.
- [libre213x](https://github.com/libre213x/libre213x) và [open-ms213x](https://github.com/columna1/open-ms213x) ghi lại MS2130S khác MS2130 ở đâu.
- [raptorq](https://github.com/cberner/raptorq), [gpui-kit](https://github.com/longbridge/gpui-kit), Jetpack Compose.

## Giấy phép

[MIT](LICENSE)
