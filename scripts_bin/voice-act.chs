# Offline Whisper voice action dispatcher & Indonesian dictation engine for Wayland/labwc
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

pid_file: "/dev/shm/voice-act.pid"
ai_flag_file: "/dev/shm/voice-act.ai"
apps_cache: "/dev/shm/voice-apps.cache"
raw_wav: "/dev/shm/voice-act-raw.wav"
clean_wav: "/dev/shm/voice-act-clean.wav"

mut model: "[home]/.local/share/whisper/ggml-small-q5_1.bin"
if [model] does not exist:
    model = "[home]/.local/share/whisper/ggml-base.bin"

mut dry_env: "0"
env "VOICE_DRY_RUN" into [dry_env] or:
    dry_env = "0"
is_dry: [dry_env] is "1"

mut force_ai: false
mut process_file: ""

cli_args: args
mut skip_next: false
mut aidx: 0
each opt in [cli_args]:
    aidx++
    if [skip_next] is true:
        skip_next = false
        skip
    if [opt] is "--ai":
        force_ai = true
        skip
    if [opt] starts with "--process-file=":
        process_file = replace "--process-file=" with "" in [opt]
        skip
    if [opt] is "--process-file":
        calc [aidx] + 1 -> [npos]
        arg [npos] into [process_file] or:
            process_file = ""
        skip_next = true
        skip

task refresh_apps_cache:
    run exec ["python3", "-c", "import os,glob\ncache='/dev/shm/voice-apps.cache'\nlb=chr(91); rb=chr(93)\ndef pkey(s):\n s=''.join(c if (c.isalnum() or c==' ') else ' ' for c in s.lower())\n s=''.join(c for c in s if c.isalnum())\n for a,b in (('ph','f'),('v','f'),('wh','w'),('oo','u'),('ou','u'),('ee','i'),('ea','i'),('ai','i'),('ay','i'),('ey','i'),('y','i'),('ck','k'),('q','k'),('ce','se'),('ci','si'),('c','k'),('z','s'),('b','p'),('d','t'),('g','k')): s=s.replace(a,b)\n out=''\n for ch in s:\n  if not out or out(len(out)-1)!=ch: out+=ch\n return out\nrows=list()\ndef emit(k,m,d,t,c):\n ln=' '.join(''.join(ch if (ch.isalnum() or ch==' ') else ' ' for ch in m.lower()).split()); pk=pkey(m)\n if ln and pk: rows.append(f'{k}\\t{ln}\\t{pk}\\t{d}\\t{t}\\t{c}\\n')\nfor df in glob.glob('/usr/share/applications/*.desktop')+glob.glob(os.path.expanduser('~/.local/share/applications/*.desktop')):\n try:\n  in_e=False; nm=ex=tm=nd=hd=''\n  for l in open(df,errors='ignore'):\n   l=l.strip()\n   if l==lb+'Desktop Entry'+rb: in_e=True; continue\n   if l.startswith(lb): in_e=False; continue\n   if not in_e: continue\n   v=l.split('=',1)(1) if '=' in l else ''\n   if not nm and l.startswith('Name='): nm=v\n   elif not ex and l.startswith('Exec='): ex=v.strip()\n   elif l.startswith('Terminal='): tm=v.lower()\n   elif l.startswith('NoDisplay='): nd=v.lower()\n   elif l.startswith('Hidden='): hd=v.lower()\n  if nm and ex and nd!='true' and hd!='true' and not ex.startswith('foot --server'):\n   tf='1' if tm=='true' else '0'; emit('APP',nm,nm,tf,ex)\n   bn=os.path.basename(next(iter(ex.split()),''))\n   if bn and bn.lower()!=nm.lower(): emit('APP',bn,nm,tf,ex)\n except Exception: pass\nfor k,d,u in (('wikipedia','Wikipedia','https://id.wikipedia.org'),('whatsapp','WhatsApp Web','https://web.whatsapp.com'),('wa','WhatsApp Web','https://web.whatsapp.com'),('youtube','YouTube','https://youtube.com'),('github','GitHub','https://github.com'),('gmail','Gmail','https://mail.google.com'),('chatgpt','ChatGPT','https://chatgpt.com'),('gemini','Gemini','https://gemini.google.com'),('telegram','Telegram Web','https://web.telegram.org'),('discord','Discord','https://discord.com/app'),('spotify','Spotify','https://open.spotify.com'),('instagram','Instagram','https://instagram.com'),('reddit','Reddit','https://reddit.com'),('maps','Google Maps','https://maps.google.com'),('drive','Google Drive','https://drive.google.com')): emit('WEB',k,d,'0',u)\nopen(cache+'.tmp','w').writelines(rows); os.replace(cache+'.tmp',cache)"] or skip

task launch_matched_app:
    mut dry_v: "0"
    env "VOICE_DRY_RUN" into [dry_v] or:
        dry_v = "0"
    dry_flag: [dry_v] is "1"
    mut safe_match: ""
    capture text from "python3 -c 'import difflib\nq=open(\"/tmp/chant_voice_otarget.in\").read().lower().strip()\ndef pkey(s): return \"\".join(c for c in s.lower() if c.isalnum())\nbest_sc=0.0; best_line=\"\"\nfor l in open(\"/dev/shm/voice-apps.cache\"):\n parts=l.rstrip(\"\\n\").split(\"\\t\")\n if len(parts)<6: continue\n kind,ln,pk,disp,tflag,cmd=parts\n sc=2.0 if ln==q else (1.5 if pk==pkey(q) else (1.1 if len(q)>=3 and q in ln else difflib.SequenceMatcher(None,q,ln).ratio()))\n if sc>best_sc: best_sc=sc; best_line=l.rstrip(\"\\n\")\nif best_sc>=0.72 and best_line: print(best_line)' 2>/dev/null" into [safe_match] or:
        safe_match = ""
    mclean: trim [safe_match]
    if [mclean] is empty:
        return
    mcols: split [mclean] by "\t"
    mut mkind: ""
    mut mdisp: ""
    mut mtflag: "0"
    mut mcmd: ""
    mut midx: 0
    each mc in [mcols]:
        if [midx] == 0:
            mkind = [mc]
        if [midx] == 3:
            mdisp = [mc]
        if [midx] == 4:
            mtflag = [mc]
        if [midx] == 5:
            mcmd = [mc]
        midx++
    write "[mkind]\n[mdisp]\n[mtflag]\n[mcmd]\n" to "/tmp/chant_voice_matched.meta" or:
        return
    if [mkind] is "WEB":
        if [dry_flag] is true:
            show "DRY_RUN_BROWSER: [mcmd]"
            exit 0
        run exec ["setsid", "-f", "sh", "-c", "for b in zen-browser zen firefox librewolf chromium google-chrome-stable brave xdg-open; do command -v \"$b\" >/dev/null 2>&1 && exec \"$b\" \"$1\"; done", "_", [mcmd]] or skip
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Aksi Instan", "Membuka [mdisp]"] or skip
        exit 0
    if [mkind] is "APP":
        if [dry_flag] is true:
            show "DRY_RUN_DESKTOP_APP ([mdisp]): [mcmd]"
            exit 0
        if [mtflag] is "1":
            run exec ["setsid", "-f", "footclient", "-e", "sh", "-c", [mcmd]] or skip
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Aksi Instan", "Menjalankan [mdisp]"] or skip
        exit 0

if [process_file] is empty:
    mut rec_pid: ""
    if [pid_file] exists:
        mut rpid_raw: ""
        read text from [pid_file] into [rpid_raw] or:
            rpid_raw = ""
        rec_pid = trim [rpid_raw]

    mut rec_alive: false
    if [rec_pid] is not empty:
        rec_alive = true
        run exec ["kill", "-0", [rec_pid]] or:
            rec_alive = false

    if [rec_alive] is false:
        run exec ["pkill", "-TERM", "-f", "pw-record.*voice-act-raw.wav"] or skip
        run exec ["rm", "-f", [raw_wav], [clean_wav], [pid_file], [ai_flag_file]] or skip
        if [force_ai] is true:
            write "1\n" to [ai_flag_file] or skip
        run exec ["setsid", "-f", "sh", "-c", "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ 0 >/dev/null 2>&1; wpctl set-volume @DEFAULT_AUDIO_SOURCE@ 1.0 >/dev/null 2>&1"] or skip
        if [apps_cache] does not exist:
            do refresh_apps_cache
        run exec ["setsid", "-f", "sh", "-c", "pgrep -x whisper-server >/dev/null 2>&1 || nice -n -10 whisper-server -m \"$1\" --host 127.0.0.1 --port 8178 -t 2 --audio-ctx 256 -l id -bs 1 -bo 1 --no-timestamps --max-context 0 -et 2.40 -lpt -1.00 -nth 0.65 >/dev/null 2>&1", "_", [model]] or skip
        run exec ["setsid", "-f", "pw-play", "/usr/share/sounds/freedesktop/stereo/message-new-instant.oga"] or skip
        sleep 100 ms
        run exec ["sh", "-c", "setsid -f pw-record --rate=16000 --channels=1 --format=s16 /dev/shm/voice-act-raw.wav >/dev/null 2>&1 & echo $! > /dev/shm/voice-act.pid"] or stop "Failed to start pw-record"
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "15000", "Merekam...", "Bicara setelah ding, Super+g untuk selesai."] or skip
        exit 0

    if [ai_flag_file] exists:
        force_ai = true
        run exec ["rm", "-f", [ai_flag_file]] or skip
    run exec ["kill", "-TERM", [rec_pid]] or skip
    sleep 120 ms
    run exec ["rm", "-f", [pid_file]] or skip
    run exec ["setsid", "-f", "pw-play", "/usr/share/sounds/freedesktop/stereo/message.oga"] or skip
    run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Voice AI: Memproses...", "Menganalisis audio..."] or skip
    if [force_ai] is true:
        run exec ["[home]/.local/bin/voice-act", "--ai", "--process-file", [raw_wav]] or:
            exit 1
    else:
        run exec ["[home]/.local/bin/voice-act", "--process-file", [raw_wav]] or:
            exit 1
    run exec ["rm", "-f", [raw_wav]] or skip
    exit 0

if [process_file] does not exist:
    exit 1

mut target_wav: [process_file]
mut ff_ok: true
run exec ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error", "-i", [process_file], "-af", "highpass=f=120,lowpass=f=7600,acompressor=threshold=-20dB:ratio=2.5:attack=3:release=50:makeup=2dB,silenceremove=start_periods=1:start_duration=0.05:start_threshold=-42dB:start_silence=0.12:stop_periods=1:stop_duration=0.25:stop_threshold=-42dB", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", [clean_wav]] or:
    ff_ok = false

if [ff_ok] is true and [clean_wav] exists:
    mut sz_s: "0"
    capture text from "stat -c %s /dev/shm/voice-act-clean.wav 2>/dev/null || echo 0" into [sz_s] or:
        sz_s = "0"
    mut sz_n: 0
    to number [sz_s] -> [sz_n] or:
        sz_n = 0
    if [sz_n] < 3200:
        run exec ["rm", "-f", [clean_wav]] or skip
        if [is_dry] is true:
            show "DRY_RUN_NOTIFY (Voice AI): Suara tidak terdengar jelas."
        else:
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "1500", "Voice AI", "Suara tidak terdengar jelas."] or skip
        exit 0
    target_wav = [clean_wav]

mut srv_up: true
run exec ["curl", "-sf", "--noproxy", "*", "--connect-timeout", "1", "-o", "/dev/null", "http://127.0.0.1:8178/"] or:
    srv_up = false

stt_out_tmp: "/tmp/chant_voice_stt.out"
if [srv_up] is true:
    run exec ["curl", "-s", "--noproxy", "*", "--connect-timeout", "1", "--max-time", "4", "http://127.0.0.1:8178/inference", "-F", "file=@[target_wav]", "-F", "language=id", "-F", "beam_size=1", "-F", "best_of=1", "-F", "max_tokens=40", "-F", "max_context=0", "-F", "audio_ctx=256", "-F", "no_timestamps=true", "-F", "temperature=0.0", "-F", "temperature_inc=0.0", "-F", "entropy_thold=2.40", "-F", "logprob_thold=-1.00", "-F", "no_speech_thold=0.65", "-F", "prompt=Transkripsi ucapan Bahasa Indonesia dan istilah komputer secara akurat.", "-F", "response_format=text", "-o", [stt_out_tmp]] or skip
else:
    run exec ["sh", "-c", "whisper-cli -m \"$1\" -l id -t 2 -bs 1 -bo 1 --audio-ctx 256 --max-context 0 --no-timestamps -et 2.40 -lpt -1.00 -nth 0.65 --prompt 'Transkripsi ucapan Bahasa Indonesia dan istilah komputer secara akurat.' -f \"$2\" > /tmp/chant_voice_stt.out 2>/dev/null", "_", [model], [target_wav]] or skip

run exec ["rm", "-f", [clean_wav]] or skip

mut raw_stt: ""
read text from [stt_out_tmp] into [raw_stt] or:
    raw_stt = ""
run exec ["rm", "-f", [stt_out_tmp]] or skip

s1: replace "\n" with " " in [raw_stt]
s2: replace "\"" with "" in [s1]
mut raw_text: trim [s2]
if [raw_text] starts with "Bukak " or [raw_text] starts with "bukak ":
    raw_text = replace "Bukak " with "buka " in [raw_text]
    raw_text = replace "bukak " with "buka " in [raw_text]
if [raw_text] starts with "Puka " or [raw_text] starts with "puka ":
    raw_text = replace "Puka " with "buka " in [raw_text]
    raw_text = replace "puka " with "buka " in [raw_text]

l01: replace "A" with "a" in [raw_text]
l02: replace "B" with "b" in [l01]
l03: replace "C" with "c" in [l02]
l04: replace "D" with "d" in [l03]
l05: replace "E" with "e" in [l04]
l06: replace "F" with "f" in [l05]
l07: replace "G" with "g" in [l06]
l08: replace "H" with "h" in [l07]
l09: replace "I" with "i" in [l08]
l10: replace "J" with "j" in [l09]
l11: replace "K" with "k" in [l10]
l12: replace "L" with "l" in [l11]
l13: replace "M" with "m" in [l12]
l14: replace "N" with "n" in [l13]
l15: replace "O" with "o" in [l14]
l16: replace "P" with "p" in [l15]
l17: replace "Q" with "q" in [l16]
l18: replace "R" with "r" in [l17]
l19: replace "S" with "s" in [l18]
l20: replace "T" with "t" in [l19]
l21: replace "U" with "u" in [l20]
l22: replace "V" with "v" in [l21]
l23: replace "W" with "w" in [l22]
l24: replace "X" with "x" in [l23]
l25: replace "Y" with "y" in [l24]
l26: replace "Z" with "z" in [l25]
p1: replace "." with "" in [l26]
p2: replace "," with "" in [p1]
p3: replace "!" with "" in [p2]
p4: replace "?" with "" in [p3]
mut lower_clean: trim [p4]

hallu_list: "|thank you|thanks|thanks for watching|thank you for watching|terima kasih|terima kasih sudah menonton|terima kasih telah menonton|subtitles|subtitle|subtitles by amara org|amara|amara org|mbc|watching|subscribe|like and subscribe|you|silence|musik|music|berbicara|suara di atas|"
hallu_needle: "|[lower_clean]|"

if [lower_clean] is empty or [hallu_list] contains [hallu_needle] or [lower_clean] contains "amara org" or [lower_clean] contains "subtitles by":
    if [is_dry] is true:
        show "DRY_RUN_NOTIFY (Voice AI): Suara tidak terdengar jelas."
    else:
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "1500", "Voice AI", "Suara tidak terdengar jelas."] or skip
    exit 0

if [lower_clean] starts with "tolong ":
    lower_clean = replace "tolong " with "" in [lower_clean]
if [lower_clean] starts with "coba ":
    lower_clean = replace "coba " with "" in [lower_clean]
if [lower_clean] starts with "silakan ":
    lower_clean = replace "silakan " with "" in [lower_clean]
lower_clean = trim [lower_clean]

mut sc_cmd: ""
mut sc_label: ""
mut sc_title: ""
mut sc_body: ""

if [lower_clean] is "volume naik" or [lower_clean] is "besarkan volume" or [lower_clean] is "suara naik":
    sc_label = "Volume Naik"
    sc_cmd = "wpctl set-volume -l 1.2 @DEFAULT_AUDIO_SINK@ 10%+"
    sc_title = "Shortcut"
    sc_body = "Volume +10%"
if [lower_clean] is "volume turun" or [lower_clean] is "kecilkan volume" or [lower_clean] is "suara turun":
    sc_label = "Volume Turun"
    sc_cmd = "wpctl set-volume @DEFAULT_AUDIO_SINK@ 10%-"
    sc_title = "Shortcut"
    sc_body = "Volume -10%"
if [lower_clean] is "mute" or [lower_clean] is "bisukan" or [lower_clean] is "unmute":
    sc_label = "Mute Toggle"
    sc_cmd = "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle"
    sc_title = "Shortcut"
    sc_body = "Audio Mute Toggle"
if [lower_clean] is "terangkan layar" or [lower_clean] is "brightness naik":
    sc_label = "Brightness Naik"
    sc_cmd = "brightnessctl set +10%"
    sc_title = "Shortcut"
    sc_body = "Brightness +10%"
if [lower_clean] is "redupkan layar" or [lower_clean] is "brightness turun":
    sc_label = "Brightness Turun"
    sc_cmd = "brightnessctl set 10%-"
    sc_title = "Shortcut"
    sc_body = "Brightness -10%"
if [lower_clean] is "screenshot" or [lower_clean] is "tangkap layar":
    sc_label = "Screenshot"
    sc_cmd = "grim - | wl-copy"
    sc_title = "Screenshot"
    sc_body = "Screenshot tersalin ke clipboard"
if [lower_clean] is "tutup tab" or [lower_clean] is "close tab":
    sc_label = "Tutup Tab"
    sc_cmd = "wtype -M ctrl -k w -m ctrl"
    sc_title = "Shortcut"
    sc_body = "Tutup Tab (Ctrl+W)"
if [lower_clean] is "tab baru" or [lower_clean] is "new tab":
    sc_label = "Tab Baru"
    sc_cmd = "wtype -M ctrl -k t -m ctrl"
    sc_title = "Shortcut"
    sc_body = "Tab Baru (Ctrl+T)"
if [lower_clean] is "pindah jendela" or [lower_clean] is "alt tab":
    sc_label = "Pindah Jendela"
    sc_cmd = "wtype -M alt -k Tab -m alt"
if [lower_clean] is "layar penuh" or [lower_clean] is "fullscreen":
    sc_label = "Fullscreen"
    sc_cmd = "wtype -k F11"
if [lower_clean] is "salin" or [lower_clean] is "copy":
    sc_label = "Salin"
    sc_cmd = "wtype -M ctrl -k c -m ctrl"
if [lower_clean] is "tempel" or [lower_clean] is "paste":
    sc_label = "Tempel"
    sc_cmd = "wtype -M ctrl -k v -m ctrl"
if [lower_clean] is "undo" or [lower_clean] is "urungkan":
    sc_label = "Undo"
    sc_cmd = "wtype -M ctrl -k z -m ctrl"
if [lower_clean] is "enter" or [lower_clean] is "kirim":
    sc_label = "Enter"
    sc_cmd = "wtype -k Return"

if [sc_cmd] is not empty:
    if [is_dry] is true:
        show "DRY_RUN_SHORTCUT ([sc_label]): [sc_cmd]"
    else:
        run exec ["setsid", "-f", "sh", "-c", [sc_cmd]] or skip
        if [sc_title] is not empty:
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "1500", [sc_title], [sc_body]] or skip
    exit 0

if [lower_clean] starts with "tutup " or [lower_clean] starts with "keluar ":
    ct1: replace "tutup " with "" in [lower_clean]
    ctarget: replace "keluar " with "" in [ct1]
    if [ctarget] is "jendela" or [ctarget] is "window" or [ctarget] is "aplikasi" or [ctarget] is "app" or [ctarget] is "browser" or [ctarget] is "zen" or [ctarget] is "firefox" or [ctarget] is "chrome":
        if [is_dry] is true:
            show "DRY_RUN_SHORTCUT (Tutup Jendela): wtype -M alt -k F4 -m alt"
        else:
            run exec ["setsid", "-f", "wtype", "-M", "alt", "-k", "F4", "-m", "alt"] or skip
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Tutup Jendela", "Menutup Jendela Aktif (Alt+F4)..."] or skip
        exit 0
    if [ctarget] is "terminal" or [ctarget] is "konsol" or [ctarget] is "shell" or [ctarget] is "foot":
        if [is_dry] is true:
            show "DRY_RUN_CLOSE_TERMINAL: pkill -n -x foot|alacritty|kitty|wezterm-gui|xfce4-terminal"
        else:
            run exec ["setsid", "-f", "sh", "-c", "pkill -n -x 'foot|alacritty|kitty|wezterm-gui|xfce4-terminal' || wtype -M alt -k F4 -m alt"] or skip
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Tutup Aplikasi", "Menutup Terminal..."] or skip
        exit 0
    protected_re: "|labwc|dinit|pipewire|wireplumber|whisper|xwayland|systemd|elogind|dbus|seatd|greetd|bash|zsh|sh|login|"
    pneedle: "|[ctarget]|"
    if [protected_re] contains [pneedle]:
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2500", "Dilindungi", "Proses sistem [ctarget] tidak boleh dimatikan."] or skip
        exit 0
    if [is_dry] is true:
        show "DRY_RUN_CLOSE_APP: pkill -TERM -fi [ctarget]"
    else:
        run exec ["setsid", "-f", "sh", "-c", "if pgrep -fi \"$1\" >/dev/null 2>&1; then pkill -TERM -fi \"$1\"; sleep 0.15; pkill -KILL -fi \"$1\" 2>/dev/null || true; else wtype -M alt -k F4 -m alt; fi", "_", [ctarget]] or skip
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Tutup Aplikasi", "Menghentikan [ctarget]..."] or skip
    exit 0

if [lower_clean] starts with "cari " or [lower_clean] starts with "search ":
    q1: replace "cari " with "" in [lower_clean]
    q2: replace "search " with "" in [q1]
    mut search_url: ""
    mut search_title: "Pencarian Google"
    mut search_q: [q2]
    if [q2] ends with " di youtube" or [q2] ends with " di yutub":
        sq1: replace " di youtube" with "" in [q2]
        search_q = replace " di yutub" with "" in [sq1]
        enc_yt: replace " " with "+" in [search_q]
        search_url = "https://www.youtube.com/results?search_query=[enc_yt]"
        search_title = "Pencarian YouTube"
    else:
        if [q2] ends with " di wikipedia" or [q2] ends with " di wiki":
            sq2: replace " di wikipedia" with "" in [q2]
            search_q = replace " di wiki" with "" in [sq2]
            enc_wk: replace " " with "+" in [search_q]
            search_url = "https://id.wikipedia.org/w/index.php?search=[enc_wk]"
            search_title = "Pencarian Wikipedia"
        else:
            search_q = replace " di google" with "" in [q2]
            enc_gg: replace " " with "+" in [search_q]
            search_url = "https://www.google.com/search?q=[enc_gg]"
    if [is_dry] is true:
        show "DRY_RUN_BROWSER: [search_url]"
    else:
        run exec ["setsid", "-f", "sh", "-c", "for b in zen-browser zen firefox librewolf chromium google-chrome-stable brave xdg-open; do command -v \"$b\" >/dev/null 2>&1 && exec \"$b\" \"$1\"; done", "_", [search_url]] or skip
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2500", [search_title], [search_q]] or skip
    exit 0

if [lower_clean] is "update sistem" or [lower_clean] is "upgrade sistem" or [lower_clean] is "perbarui sistem" or [lower_clean] is "buka terminal dan update":
    if [is_dry] is true:
        show "DRY_RUN_TERMINAL_CMD: sudo pacman -Syu"
    else:
        run exec ["setsid", "-f", "footclient", "-e", "bash", "-c", "sudo pacman -Syu; echo ''; read -rp 'Selesai. Tekan Enter untuk menutup...'"] or skip
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2500", "Aksi Instan", "Terminal: sudo pacman -Syu"] or skip
    exit 0

if [lower_clean] starts with "buka " or [lower_clean] starts with "open " or [lower_clean] starts with "jalankan ":
    o1: replace "buka " with "" in [lower_clean]
    o2: replace "open " with "" in [o1]
    otarget: replace "jalankan " with "" in [o2]

    if [otarget] is "browser" or [otarget] is "peramban" or [otarget] is "zen":
        if [is_dry] is true:
            show "DRY_RUN_BROWSER: default"
        else:
            run exec ["setsid", "-f", "sh", "-c", "for b in zen-browser zen firefox librewolf chromium brave xdg-open; do command -v \"$b\" >/dev/null 2>&1 && exec \"$b\"; done"] or skip
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Aksi Instan", "Membuka Browser..."] or skip
        exit 0

    if [otarget] is "terminal" or [otarget] is "konsol" or [otarget] is "shell" or [otarget] is "foot":
        if [is_dry] is true:
            show "DRY_RUN_TERMINAL_OPEN: footclient"
        else:
            run exec ["setsid", "-f", "footclient"] or skip
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Aksi Instan", "Membuka Terminal..."] or skip
        exit 0

    if [otarget] is "launcher" or [otarget] is "fuzzel" or [otarget] is "menu" or [otarget] is "aplikasi":
        if [is_dry] is true:
            show "DRY_RUN_APP: fuzzel"
        else:
            run exec ["setsid", "-f", "fuzzel"] or skip
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Aksi Instan", "Membuka Fuzzel..."] or skip
        exit 0

    mut dir_path: ""
    if [otarget] is "folder" or [otarget] is "home" or [otarget] is "file manager":
        dir_path = [home]
    if [otarget] is "downloads" or [otarget] is "download" or [otarget] is "folder downloads" or [otarget] is "unduhan":
        dir_path = "[home]/Downloads"
    if [otarget] is "documents" or [otarget] is "dokumen" or [otarget] is "folder documents":
        dir_path = "[home]/Documents"
    if [otarget] is "config" or [otarget] is "konfigurasi":
        dir_path = "[home]/.config"
    if [otarget] is "config labwc" or [otarget] is "labwc":
        dir_path = "[home]/.config/labwc"
    if [otarget] is "projects" or [otarget] is "proyek":
        dir_path = "[home]/Projects"

    if [dir_path] is not empty:
        if [is_dry] is true:
            show "DRY_RUN_DIR: [dir_path]"
        else:
            run exec ["setsid", "-f", "sh", "-c", "for fm in thunar pcmanfm pcmanfm-qt nemo dolphin nautilus xdg-open; do command -v \"$fm\" >/dev/null 2>&1 && exec \"$fm\" \"$1\"; done", "_", [dir_path]] or skip
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2000", "Aksi Instan", "Membuka [dir_path]"] or skip
        exit 0

    do refresh_apps_cache
    ot_tmp: "/tmp/chant_voice_otarget.in"
    write [otarget] to [ot_tmp] or skip
    do launch_matched_app
    run exec ["rm", "-f", [ot_tmp]] or skip

is_q: [lower_clean] starts with "tanya " or [lower_clean] starts with "jelaskan " or [lower_clean] starts with "hitung " or [lower_clean] starts with "berapa " or [lower_clean] starts with "apa " or [lower_clean] starts with "siapa " or [lower_clean] starts with "kapan " or [lower_clean] starts with "dimana " or [lower_clean] starts with "mengapa " or [lower_clean] starts with "kenapa " or [lower_clean] starts with "bagaimana "

if [is_q] is true or [force_ai] is true:
    q_in_tmp: "/tmp/chant_voice_qa.in"
    write [raw_text] to [q_in_tmp] or stop "Failed to stage QA input"
    mut calc_out: ""
    capture text from "python3 -c 'import re\ns=open(\"/tmp/chant_voice_qa.in\").read().lower()\ns=\" \".join(\"\".join(c if (c.isalnum() or c in \"+-*/. \") else \" \" for c in s).split())\ns=re.sub(r\"^(?:hitung|berapa)\\s+\",\"\",s)\nfor w,op in ((r\"\\b(?:tambah|ditambah|plus)\\b\",\"+\"),(r\"\\b(?:kurang|dikurangi|minus)\\b\",\"-\"),(r\"\\b(?:kali|dikali|x)\\b\",\"*\"),(r\"\\b(?:bagi|dibagi)\\b\",\"/\"),(r\"\\bpersen\\b\",\"/100\")): s=re.sub(w,op,s)\ns=s.replace(\" \",\"\")\nif s and any(op in s for op in \"+-*/\") and all(c in \"0123456789.+-*/\" for c in s):\n print(f\"{eval(s):.6g}\")' 2>/dev/null" into [calc_out] or:
        calc_out = ""
    cclean: trim [calc_out]
    if [cclean] is not empty:
        run exec ["rm", "-f", [q_in_tmp]] or skip
        if [is_dry] is true:
            show "DRY_RUN_LOCAL_CALC: [raw_text] = [cclean]"
        else:
            cc_tmp: "/tmp/chant_voice_calc.clip"
            write [cclean] to [cc_tmp] or skip
            run "wl-copy < /tmp/chant_voice_calc.clip" or skip
            run exec ["rm", "-f", [cc_tmp]] or skip
            run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "8000", "Hasil Hitung", [cclean]] or skip
        exit 0

    mut qa_ans: ""
    capture text from "timeout 3 tgpt -q --provider \"\${AI_PROVIDER:-pollinations}\" --preprompt 'Kamu asisten faktual berbahasa Indonesia. Jawab pertanyaan user dengan ringkas dan padat (maksimal 2 kalimat). DILARANG keras mengarang fakta. Jika tidak yakin, jawab persis: BELUM_PASTI' \"$(cat /tmp/chant_voice_qa.in)\" </dev/null 2>/dev/null" into [qa_ans] or:
        qa_ans = ""
    run exec ["rm", "-f", [q_in_tmp]] or skip
    q1: replace "\r" with "" in [qa_ans]
    q2: replace "\n" with " " in [q1]
    qclean: trim [q2]
    if [qclean] is empty or [qclean] contains "BELUM_PASTI" or [qclean] contains "FreeUsageLimitError":
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "3500", "Asisten AI", "Belum dapat memastikan jawaban untuk pertanyaan tersebut."] or skip
        exit 0
    if [is_dry] is true:
        show "DRY_RUN_ASSISTANT_ANSWER: [qclean]"
    else:
        qa_clip: "/tmp/chant_voice_qa.clip"
        write [qclean] to [qa_clip] or skip
        run "wl-copy < /tmp/chant_voice_qa.clip" or skip
        run exec ["rm", "-f", [qa_clip]] or skip
        run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "10000", "Asisten AI", [qclean]] or skip
    exit 0

if [is_dry] is true:
    show "DRY_RUN_DICTATION: [raw_text]"
    exit 0

dic_tmp: "/tmp/chant_voice_dic.clip"
write [raw_text] to [dic_tmp] or stop "Failed to stage dictation text"
run "wl-copy < /tmp/chant_voice_dic.clip" or skip
run exec ["rm", "-f", [dic_tmp]] or skip
run exec ["wtype", "-d", "0", [raw_text]] or skip
run exec ["setsid", "-f", "notify-send", "-r", "995", "-a", "voice-hud", "-t", "2500", "Selesai (Dikte)", [raw_text]] or skip
