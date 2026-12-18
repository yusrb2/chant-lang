# 01: Variabel, Imutabilitas Default & Mutasi Eksplisit ([E002])
# Semua binding di Chant bersifat immutable secara default (seperti `let` di Rust / `const` di JS).

app: TEXT = "Chant"
base_points: NUMBER = 10

# Tambahkan `mut` secara sadar jika nilainya memang perlu berubah.
mut score: NUMBER = [base_points]
score += 5
score += 2 * 3

# Menghapus `mut` pada `score` akan ditolak oleh compiler dengan error [E002].
show "Selamat datang di [app]! Skor akhir: [score]"
