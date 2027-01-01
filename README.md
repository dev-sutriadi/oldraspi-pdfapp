# Ruztpi PDF (`rpdf`)

Pembaca dan pengolah PDF sederhana untuk Raspberry Pi 1 (ARMv6) dengan Alpine Linux, X11, dan IceWM atau
`rdesk`. Tampilan dan nama mengikuti aplikasi [Ruztpi](https://github.com/dev-sutriadi/oldraspi-desktop)
lainnya.

![Ruztpi PDF](docs/rpdf.png)

## Pasang

Dari [apkrepo](https://github.com/dev-sutriadi/apkrepo) (setelah repo itu ditambahkan):

```sh
sudo apk update && sudo apk add rpdf
```

Halaman digambar oleh `mutool` dari paket Alpine `mupdf-tools`, yang ada di repositori
**community**. Pastikan baris `.../v3.25/community` di `/etc/apk/repositories` aktif.

## Fitur

- Buka dari menu, `Ctrl+O`, atau `rpdf berkas.pdf`; PDF berkata sandi didukung.
- Pindah halaman, lompat ke halaman tertentu, dan halaman terakhir yang dibaca diingat.
- Halaman bersambung ke bawah saat digulir; "Satu halaman" (`F`) menampilkannya satu per satu.
- Paskan lebar, satu halaman, ukuran asli, perbesar 25% sampai 300%, putar, layar penuh.
- Cari teks dengan sorotan hasil.
- Atur halaman: putar, hapus, pindah, sisipkan halaman kosong.
- Gabungkan atau sisipkan PDF lain, ambil halaman ke berkas baru, pisah dokumen per sekian halaman.
- Pasang atau hapus kata sandi (AES-256), simpan salinan yang diperkecil, ekspor halaman ke PNG
  dan teks ke `.txt`.
- Tambah teks, catatan tempel, gambar atau cap (PNG, JPEG), stabilo, garis bawah, coretan, pena,
  garis, panah, kotak, elips, dan tip-ex, dengan pilihan warna dan ukuran huruf.
- Urungkan dan ulangi. Berkas asli baru berubah saat disimpan.

| Tombol | Guna |
|---|---|
| `Ctrl+O` | Buka dokumen |
| `Page Down` / `Spasi`, `Page Up` / `Backspace` | Gulir satu layar, lanjut ke halaman sebelah |
| Panah, roda tetikus, seret | Gulir |
| `Home`, `End`, `Ctrl+G` | Halaman pertama, terakhir, nomor tertentu |
| `+`, `-`, `1`, `W`, `F` | Perbesar, perkecil, 100%, paskan lebar, satu halaman |
| `L`, `R` | Putar ke kiri, ke kanan |
| `Ctrl+F` atau `/`, `F3`, `Shift+F3` | Cari, hasil berikutnya, sebelumnya |
| `F11` atau klik ganda | Layar penuh |
| `Ctrl+S`, `Ctrl+Shift+S` | Simpan, simpan sebagai |
| `Ctrl+Z`, `Ctrl+Y` | Urungkan, ulangi |
| `Ctrl+L`, `Ctrl+R`, `Del` | Putar halaman ke kiri, ke kanan, hapus halaman |
| `T`, `N`, `G` | Teks, catatan tempel, gambar |
| `S`, `U`, `D` | Stabilo, garis bawah, coret teks |
| `P`, `I`, `A`, `K`, `E`, `X` | Pena, garis, panah, kotak, elips, tip-ex |
| `Esc` | Lepas alat, hapus sorotan pencarian, keluar dari layar penuh |
| `Q`, `Ctrl+Q` | Keluar |

Kotak teks dan catatan bisa diketik dengan keyboard Arab, Rusia, atau Yunani. Huruf Arab di kotak teks tampil bersambung kanan-ke-kiri dan berakhir di titik klik, juga setelah disimpan.

## Cara kerja dan batasnya

- `rpdf` sendiri adalah biner kecil tanpa pustaka PDF. Satu proses `mutool` dibiarkan menyala dan
  menggambar halaman di latar belakang dengan prioritas rendah (`nice 10`), jadi dokumen tidak
  dibaca ulang untuk setiap halaman dan jendela tetap tanggap.
- Yang terlihat di layar digambar lebih dulu. Halaman dengan lebih dari 4.000 obyek digambar per
  lajur dan muncul bertahap. Halaman yang sudah terlewat dihentikan bila terlalu lama.
- Saat menggulir, isi jendela digeser oleh server X dan hanya bagian baru yang dikirim.
- Goresan pena dan bentuk langsung digambar oleh `rpdf`, lalu ditulis ke dokumen setelah jeda 1,5
  detik. Goresan yang ditulis bersama juga diurungkan bersama.
- Halaman berikutnya disiapkan lebih dulu bila muat di memori (sekitar 32 MB untuk gambar halaman).
- Halaman berisi gambar besar atau vektor rumit akan lambat di Pi 1.
- Pencarian membaca dokumen beberapa halaman sekaligus dan hanya menemukan teks dalam satu baris.
  PDF hasil pindaian tanpa lapisan teks tidak bisa dicari.
- Teks asli dokumen tidak bisa diubah. Tip-ex hanya menutupi: isi di bawahnya masih ada di
  berkas, jadi jangan dipakai untuk menyembunyikan data rahasia.
- Mengubah PDF yang bertanda tangan digital membuat tanda tangannya tidak berlaku.
- Halaman sisipan kehilangan tautan dan isian formulirnya. Berkas berkata sandi tidak bisa
  disisipkan sebelum kata sandinya dihapus. Kata sandi baru tidak boleh memuat koma.
- Salinan "diperkecil" hanya memampatkan ulang; gambar tidak diturunkan resolusinya, sehingga
  hasil pindaian hampir tidak mengecil.
- Perubahan dikerjakan pada salinan di `~/.cache/rpdf`, dan urungkan menyimpan 10 langkah.
- Belum ada daftar isi, pemilihan atau penyalinan teks, tautan, dan pencetakan.
- Saat mencari teks dan mengekspor, kata sandi dokumen diteruskan ke `mutool` sebagai argumen,
  sehingga terlihat di daftar proses selama `mutool` berjalan.
- Halaman terakhir dibaca disimpan di `~/.config/rpdf/recent` (50 dokumen).

## Membangun

```sh
cargo test --locked
sh armv6/build-armv6-musl.sh   # butuh gcc-arm-linux-gnueabihf dan target Rust musleabihf
```

Untuk mencoba di komputer biasa, pasang `mupdf-tools` atau arahkan `RPDF_MUTOOL` ke `mutool`.

Lisensi MIT. MuPDF (AGPL) tidak disertakan dalam biner ini; ia dipasang terpisah dan dijalankan
sebagai program lain.
