# Chant Progressive Examples (*Zero to Real Script*)

Ikuti urutan 6 skrip berikut untuk memahami konsep inti `chant` sekaligus membangun model mental universal untuk Rust, Go, Python, C, dan JavaScript:

1. [`01_hello_vars.chs`](01_hello_vars.chs) — Output `show`, variabel immutable secara default (`x:`), `mut`, dan `+=` (`[E002]`).
2. [`02_input_guards.chs`](02_input_guards.chs) — Input eksternal `arg` / `env` dengan fallback default, konversi eksplisit `to number`, `or stop`, dan *guard clause* `stop "..." if`.
3. [`03_lists_and_loops.chs`](03_lists_and_loops.chs) — `LIST`, iterasi `each`, akses indeks aman `get [list][idx] -> ... or skip`, serta `skip if` / `break if` untuk menjaga kode tetap datar (`[E005]`).
4. [`04_stream_file.chs`](04_stream_file.chs) — Iterasi streaming `each line in file`, transformasi teks murni `trim |> lower`, destructuring `split`, dan output warna ANSI.
5. [`05_safe_exec.chs`](05_safe_exec.chs) — Eksekusi proses bebas-shell `capture exec [...]` yang aman membawa input `[TAINTED]` tanpa celah *command injection* (`[E006]`).
6. [`06_functions_and_tests.chs`](06_functions_and_tests.chs) — Fungsi murni `task ... -> <TYPE>`, *early return*, serta blok unit test bawaan `test "..."` / `assert` (`chant test`).
7. [`09_enum_match.chs`](09_enum_match.chs) — Tipe `enum` ringan berbasis integer compile-time, percabangan datar `match` exhaustive, serta generator dokumentasi `chant doc`.

## Perintah Belajar Utama

```bash
# Jalankan skrip langsung dalam 1 langkah (tanpa mengurus binary output)
chant run examples/01_hello_vars.chs
chant run examples/02_input_guards.chs -- 42

# Jalankan unit test bawaan pada skrip
chant test examples/06_functions_and_tests.chs

# Lihat tipe hasil inferensi, mutabilitas, status TAINTED/CLEAN, dan fungsi [pure]/[effect]
chant inspect examples/04_stream_file.chs
chant inspect --map examples/06_functions_and_tests.chs

# Cek ketat (termasuk best-practice lints W001..W005)
chant check --strict examples/06_functions_and_tests.chs

# Pelajari alasan & padanan bahasa lain dari kode diagnostik apa pun
chant explain E002
chant explain RETURN
chant explain TEST
```
