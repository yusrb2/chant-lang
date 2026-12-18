# Capture screen region via slurp+grim, run Tesseract OCR, and copy text to clipboard
import "./lib/sys.chs"

if not call sys_cmd_exists("tesseract"):
    call sys_notify("OCR Snap", "987", "4000", "OCR Snap", "Pasang tesseract: sudo pacman -S tesseract tesseract-data-eng")
    exit 1

geom: call sys_slurp_geom()
if [geom] is empty:
    exit 0

png_tmp: "/tmp/chant_ocr_snap.png"
run exec ["grim", "-g", [geom], [png_tmp]] or:
    exit 0

mut ocr_raw: ""
capture exec ["tesseract", [png_tmp], "stdout", "--psm", "6"] -> [ocr_raw] or:
    run exec ["rm", "-f", [png_tmp]] or skip
    exit 0
run exec ["rm", "-f", [png_tmp]] or skip

ocr_lines: split [ocr_raw] by "\n"
mut clean_lines: []
mut preview_parts: []
mut line_cnt: 0
each line in [ocr_lines]:
    trimmed: trim [line]
    skip if [trimmed] is empty
    add [trimmed] to [clean_lines]
    if [line_cnt] < 3:
        add [trimmed] to [preview_parts]
    line_cnt++

if [clean_lines] is empty:
    call sys_notify("OCR Snap", "987", "2500", "OCR Snap", "Tidak ada teks terdeteksi")
    exit 0

full_txt: join [clean_lines] with "\n"
preview: join [preview_parts] with " "

out_tmp: "/tmp/chant_ocr_out.txt"
write "[full_txt]\n" to [out_tmp] or stop "Failed to stage OCR output"
run "wl-copy < /tmp/chant_ocr_out.txt" or skip
run exec ["rm", "-f", [out_tmp]] or skip
call sys_notify("OCR Snap", "987", "4500", "OCR Disalin", [preview])
