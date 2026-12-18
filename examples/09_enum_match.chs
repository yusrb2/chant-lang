# 09_enum_match.chs — Enum tipe-aman & percabangan datar `match`

# Status eksekusi job yang direpresentasikan sebagai enum integer compile-time.
enum Status:
    IDLE
    RUNNING
    DONE

# Memetakan `Status` menjadi label status yang mudah dibaca.
# Exhaustive `match` memastikan semua varian ditangani tanpa `if`/`else` bersarang.
task deskripsi_status(s: Status) -> TEXT:
    match [s]:
        Status.IDLE -> return "menunggu"
        Status.RUNNING -> return "jalan"
        Status.DONE -> return "selesai"

# Memilih `Status` berikutnya berdasarkan kode status numerik.
task status_dari_kode(kode: NUMBER) -> Status:
    match [kode]:
        0 -> return Status.IDLE
        1 -> return Status.RUNNING
        _ -> return Status.DONE

test "enum match exhaustive dan task enum":
    assert call deskripsi_status(Status.IDLE) is "menunggu"
    assert call deskripsi_status(Status.RUNNING) is "jalan"
    assert call deskripsi_status(Status.DONE) is "selesai"
    assert call status_dari_kode(0) is Status.IDLE
    assert call status_dari_kode(1) is Status.RUNNING
    assert call status_dari_kode(99) is Status.DONE

state: Status = Status.RUNNING
label: call deskripsi_status([state])
show "State [state] -> [label]"
