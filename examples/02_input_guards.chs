# 02: Input Eksternal (`arg`, `env`), Konversi Eksplisit & Guard Clause
# Tidak ada magic coercion: teks angka wajib dikonversi eksplisit lewat `to number`.

arg 1 or "25" -> [raw_limit]
env "CHANT_ENV" or "dev" -> [profile]

# Hentikan lebih awal dengan pesan jelas jika nilai input kosong.
stop "Profil lingkungan tidak boleh kosong" if [profile] is empty

to number [raw_limit] -> [limit] or stop "Argumen batas harus berupa angka valid"
stop "Batas terlalu besar (maks 10000)" if [limit] > 10000

show "Profil=[profile] Batas=[limit]"
