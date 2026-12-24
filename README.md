# Ruztpi PDF (`rpdf`)

Pembaca PDF sederhana untuk Raspberry Pi 1 (ARMv6) dengan Alpine Linux, X11, dan IceWM atau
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
- Paskan lebar, satu halaman, ukuran asli, perbesar 25% sampai 300%, putar, layar penuh.
- Cari teks dengan sorotan hasil.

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
| `Esc` | Hapus sorotan pencarian, keluar dari layar penuh |
| `Q`, `Ctrl+Q` | Keluar |

## Cara kerja dan batasnya

- `rpdf` sendiri adalah biner kecil tanpa pustaka PDF. Setiap halaman digambar oleh `mutool` di
  latar belakang, jadi jendela tetap tanggap saat halaman rumit sedang diproses.
- Halaman berikutnya disiapkan lebih dulu bila muat di memori (sekitar 32 MB untuk gambar halaman).
- Halaman berisi gambar besar atau vektor rumit akan lambat di Pi 1.
- Pencarian membaca dokumen beberapa halaman sekaligus dan hanya menemukan teks dalam satu baris.
  PDF hasil pindaian tanpa lapisan teks tidak bisa dicari.
- Belum ada daftar isi, pemilihan atau penyalinan teks, tautan, dan pencetakan.
- Kata sandi dokumen diteruskan ke `mutool` sebagai argumen, sehingga terlihat di daftar proses
  selama `mutool` berjalan.
- Halaman terakhir dibaca disimpan di `~/.config/rpdf/recent` (50 dokumen).

## Membangun

```sh
cargo test --locked
sh armv6/build-armv6-musl.sh   # butuh gcc-arm-linux-gnueabihf dan target Rust musleabihf
```

Untuk mencoba di komputer biasa, pasang `mupdf-tools` atau arahkan `RPDF_MUTOOL` ke `mutool`.

Lisensi MIT. MuPDF (AGPL) tidak disertakan dalam biner ini; ia dipasang terpisah dan dijalankan
sebagai program lain.
