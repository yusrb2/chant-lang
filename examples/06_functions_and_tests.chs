# 06_functions_and_tests.chs — Fungsi murni (`return`) & unit testing bawaan (`test` / `assert`)

# Fungsi murni menerima input lewat parameter dan mengembalikan nilai (`-> NUMBER`).
# Early `return` menjaga alur datar tanpa nested `if` berlapis ([E005]).
task hitung_skor(bobot: NUMBER) -> NUMBER:
    if [bobot] < 0:
        return 0
    if [bobot] > 100:
        return 300
    return [bobot] * 3

# Fungsi murni `TEXT` yang memetakan angka menjadi label kategori.
task label_prioritas(nilai: NUMBER) -> TEXT:
    if [nilai] >= 150:
        return "TINGGI"
    if [nilai] >= 30:
        return "SEDANG"
    return "RENDAH"

# Blok `test "..."` hanya dijalankan oleh `chant test <file.chs>`
# dan otomatis dikecualikan dari binary produksi `chant build`.
test "hitung_skor batas normal dan negatif":
    assert call hitung_skor(5) is 15
    assert call hitung_skor(-2) is 0
    assert call hitung_skor(150) is 300

test "label_prioritas kategori teks":
    assert call label_prioritas(200) is "TINGGI"
    assert call label_prioritas(45) starts with "SED"
    assert call label_prioritas(0) is "RENDAH"

# Kode produksi saat dijalankan via `chant run` atau `chant build`:
hasil_skor: call hitung_skor(20)
kategori: call label_prioritas([hasil_skor])
show "Skor = [hasil_skor], Prioritas = [kategori]"
