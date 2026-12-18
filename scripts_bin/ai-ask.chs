# CLI & Wayland HUD AI assistant wrapper around tgpt + fuzzel + mako + wl-copy
mut home: "/home/yusrTix"
env "HOME" into [home] or:
    home = "/home/yusrTix"

mut provider: "kilocode"
env "AI_PROVIDER" into [provider] or:
    provider = "kilocode"

mut rotate: "kilocode,powerbrain,pollinations,isou"
env "AI_ROTATE_PROVIDERS" into [rotate] or:
    rotate = "kilocode,powerbrain,pollinations,isou"

tr: "[home]/.local/bin/toggle-run"

mut arg1: ""
arg 1 into [arg1] or:
    arg1 = ""

if [arg1] is "-h" or [arg1] is "--help":
    show "Usage: ai-ask (OPTION | PROMPT)"
    show "  --ask            Tanya AI via Fuzzel -> hasil ke HUD notifikasi (default)"
    show "  --fuzzel-view    Tanya AI via Fuzzel -> tampilkan hasil di Fuzzel + copy"
    show "  --clip           Analisis isi clipboard saat ini"
    show "  --cmd (DESC)     Generate perintah shell saja & salin ke clipboard"
    show "  --chat           Buka chat interaktif tgpt di footclient"
    show "  --pipe           Baca input dari stdin pipe"
    show "  -h, --help       Tampilkan bantuan"
    exit 0

if [arg1] is "--pipe":
    read text from "/dev/stdin" into [pipe_in] or:
        exit 0
    if [pipe_in] is empty:
        exit 0
    p_tmp: "/tmp/chant_ai_pipe.in"
    write [pipe_in] to [p_tmp] or stop "Failed to stage stdin"
    mut ans: ""
    capture text from "timeout 25 tgpt --provider \"${AI_PROVIDER:-kilocode}\" --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -q --preprompt 'Jawab sangat ringkas, padat, tanpa markdown berlebih, langsung ke solusi (konteks: Artix Linux dinit/labwc, Windows Pro/Dynamics AX 2012, IT Support). Analisis dan berikan solusi singkat:' \"$(cat /tmp/chant_ai_pipe.in)\" </dev/null 2>/dev/null" into [ans] or:
        run exec ["rm", "-f", [p_tmp]] or skip
        exit 1
    run exec ["rm", "-f", [p_tmp]] or skip
    clean_ans: replace "\r" with "" in [ans]
    show "[clean_ans]"
    exit 0

if [arg1] is "--chat":
    run exec [[tr], "win", "tui-app", "footclient", "--app-id=tui-app", "--title=AI Chat ([provider])", "-e", "tgpt", "--provider", [provider], "--rotate", [rotate], "-i"] or:
        exit 1
    exit 0

if [arg1] is "--clip":
    mut raw_clip: ""
    capture text from "wl-paste -n 2>/dev/null" into [raw_clip] or:
        raw_clip = ""
    clip: trim [raw_clip]
    if [clip] is empty:
        run exec ["notify-send", "-u", "critical", "-a", "ai-hud", "-r", "981", "-t", "5000", "AI Error", "Clipboard kosong."] or skip
        exit 0
    run exec ["notify-send", "-a", "ai-hud", "-r", "981", "-t", "4000", "AI Menganalisis Clipboard...", "Provider: [provider]"] or skip
    c_tmp: "/tmp/chant_ai_clip.in"
    write [clip] to [c_tmp] or stop "Failed to stage clipboard"
    mut raw_ans: ""
    capture text from "timeout 25 tgpt --provider \"${AI_PROVIDER:-kilocode}\" --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -q --preprompt 'Jawab sangat ringkas, padat, tanpa markdown berlebih, langsung ke solusi (konteks: Artix Linux dinit/labwc, Windows Pro/Dynamics AX 2012, IT Support). Analisis teks/error berikut:' \"$(cat /tmp/chant_ai_clip.in)\" </dev/null 2>/dev/null" into [raw_ans] or:
        raw_ans = ""
    run exec ["rm", "-f", [c_tmp]] or skip
    c1: replace "\r" with "" in [raw_ans]
    ans: trim [c1]
    if [ans] is empty:
        run exec ["notify-send", "-u", "critical", "-a", "ai-hud", "-r", "981", "-t", "5000", "AI Error", "Gagal mendapat respons AI (timeout atau provider sibuk)."] or skip
        exit 1
    out_tmp: "/tmp/chant_ai_hud.out"
    write [ans] to [out_tmp] or skip
    run "wl-copy < /tmp/chant_ai_hud.out" or skip
    run exec ["rm", "-f", [out_tmp]] or skip
    run exec ["makoctl", "dismiss", "-a"] or skip
    run exec ["notify-send", "-a", "ai-hud", "-r", "981", "-t", "15000", "Hasil Analisis Clipboard (Tersalin ke Clipboard)", [ans]] or skip
    exit 0

if [arg1] is "--cmd":
    cli_args: args
    mut qparts: []
    mut idx: 0
    each a in [cli_args]:
        if [idx] >= 1:
            add [a] to [qparts]
        idx++
    mut q: join [qparts] with " "
    q = trim [q]
    if [q] is empty:
        mut r_q: ""
        capture text from "\"${HOME:-/home/yusrTix}/.local/bin/toggle-run\" menu fuzzel --dmenu --prompt='AI Shell Cmd> ' --width=64 --lines=0 < /dev/null" into [r_q] or:
            exit 0
        q = trim [r_q]
    if [q] is empty:
        exit 0
    run exec ["notify-send", "-a", "ai-hud", "-r", "981", "-t", "4000", "AI Membuat Perintah...", [q]] or skip
    q_tmp: "/tmp/chant_ai_cmd.in"
    write [q] to [q_tmp] or stop "Failed to stage cmd query"
    mut raw_cmd: ""
    capture text from "timeout 25 tgpt --provider \"${AI_PROVIDER:-kilocode}\" --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -s -q \"$(cat /tmp/chant_ai_cmd.in)\" </dev/null 2>/dev/null" into [raw_cmd] or:
        raw_cmd = ""
    run exec ["rm", "-f", [q_tmp]] or skip
    c1: replace "\r" with "" in [raw_cmd]
    clines: split [c1] by "\n"
    mut final_cmd: ""
    each cl in [clines]:
        tr: trim [cl]
        if [tr] is empty or [tr] starts with "```":
            skip
        final_cmd = [tr]
        stop
    if [final_cmd] is empty:
        run exec ["notify-send", "-u", "critical", "-a", "ai-hud", "-r", "981", "-t", "5000", "AI Error", "Gagal membuat perintah shell."] or skip
        exit 1
    co_tmp: "/tmp/chant_ai_cmd.out"
    write [final_cmd] to [co_tmp] or skip
    run "wl-copy < /tmp/chant_ai_cmd.out" or skip
    run exec ["rm", "-f", [co_tmp]] or skip
    run exec ["notify-send", "-a", "ai-hud", "-r", "981", "-t", "8000", "AI Command Disalin", [final_cmd]] or skip
    exit 0

if [arg1] is "--fuzzel-view":
    mut r_q2: ""
    capture text from "\"${HOME:-/home/yusrTix}/.local/bin/toggle-run\" menu fuzzel --dmenu --prompt='AI> ' --width=64 --lines=0 < /dev/null" into [r_q2] or:
        exit 0
    q2: trim [r_q2]
    if [q2] is empty:
        exit 0
    run exec ["notify-send", "-a", "ai-hud", "-r", "981", "-t", "4000", "AI Berpikir...", [q2]] or skip
    q2_tmp: "/tmp/chant_ai_fv.in"
    write [q2] to [q2_tmp] or stop "Failed to stage query"
    mut raw_a2: ""
    capture text from "timeout 25 tgpt --provider \"${AI_PROVIDER:-kilocode}\" --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -q --preprompt 'Jawab sangat ringkas, padat, tanpa markdown berlebih, langsung ke solusi (konteks: Artix Linux dinit/labwc, Windows Pro/Dynamics AX 2012, IT Support).' \"$(cat /tmp/chant_ai_fv.in)\" </dev/null 2>/dev/null" into [raw_a2] or:
        raw_a2 = ""
    run exec ["rm", "-f", [q2_tmp]] or skip
    c2: replace "\r" with "" in [raw_a2]
    ans2: trim [c2]
    if [ans2] is empty:
        run exec ["notify-send", "-u", "critical", "-a", "ai-hud", "-r", "981", "-t", "5000", "AI Error", "Gagal mendapat respons AI."] or skip
        exit 1
    fv_out: "/tmp/chant_ai_fv.out"
    write "[ans2]\n" to [fv_out] or skip
    run "wl-copy < /tmp/chant_ai_fv.out" or skip
    run exec ["makoctl", "dismiss", "-a"] or skip
    run "fold -s -w 76 /tmp/chant_ai_fv.out | fuzzel --dmenu --prompt='Hasil (Enter=Copy) > ' --width=80 --lines=16 >/dev/null" or skip
    run exec ["rm", "-f", [fv_out]] or skip
    exit 0

if [arg1] is "--ask" or [arg1] is empty:
    mut r_q3: ""
    capture text from "\"${HOME:-/home/yusrTix}/.local/bin/toggle-run\" menu fuzzel --dmenu --prompt='AI> ' --width=64 --lines=0 < /dev/null" into [r_q3] or:
        exit 0
    q3: trim [r_q3]
    if [q3] is empty:
        exit 0
    if [q3] starts with "!":
        cmd_desc: replace "!" with "" in [q3]
        run exec ["[home]/.local/bin/ai-ask", "--cmd", [cmd_desc]] or:
            exit 1
        exit 0
    run exec ["notify-send", "-a", "ai-hud", "-r", "981", "-t", "4000", "AI Berpikir...", [q3]] or skip
    mut actual_q: [q3]
    mut use_isou: false
    if [q3] starts with "?":
        actual_q = replace "?" with "" in [q3]
        use_isou = true
    q3_tmp: "/tmp/chant_ai_ask.in"
    write [actual_q] to [q3_tmp] or stop "Failed to stage ask query"
    mut raw_a3: ""
    if [use_isou] is true:
        capture text from "timeout 25 tgpt --provider isou --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -q --preprompt 'Jawab sangat ringkas, padat, tanpa markdown berlebih, langsung ke solusi (konteks: Artix Linux dinit/labwc, Windows Pro/Dynamics AX 2012, IT Support).' \"$(cat /tmp/chant_ai_ask.in)\" </dev/null 2>/dev/null" into [raw_a3] or:
            raw_a3 = ""
    else:
        capture text from "timeout 25 tgpt --provider \"${AI_PROVIDER:-kilocode}\" --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -q --preprompt 'Jawab sangat ringkas, padat, tanpa markdown berlebih, langsung ke solusi (konteks: Artix Linux dinit/labwc, Windows Pro/Dynamics AX 2012, IT Support).' \"$(cat /tmp/chant_ai_ask.in)\" </dev/null 2>/dev/null" into [raw_a3] or:
            raw_a3 = ""
    run exec ["rm", "-f", [q3_tmp]] or skip
    c3: replace "\r" with "" in [raw_a3]
    ans3: trim [c3]
    if [ans3] is empty:
        run exec ["notify-send", "-u", "critical", "-a", "ai-hud", "-r", "981", "-t", "5000", "AI Error", "Gagal mendapat respons AI."] or skip
        exit 1
    ask_out: "/tmp/chant_ai_ask.out"
    write [ans3] to [ask_out] or skip
    run "wl-copy < /tmp/chant_ai_ask.out" or skip
    run exec ["rm", "-f", [ask_out]] or skip
    run exec ["makoctl", "dismiss", "-a"] or skip
    run exec ["notify-send", "-a", "ai-hud", "-r", "981", "-t", "15000", "AI Jawaban (Tersalin ke Clipboard)", [ans3]] or skip
    exit 0

all_args: args
prompt_str: join [all_args] with " "
pr_tmp: "/tmp/chant_ai_pos.in"
write [prompt_str] to [pr_tmp] or stop "Failed to stage prompt"
mut raw_ap: ""
capture text from "timeout 25 tgpt --provider \"${AI_PROVIDER:-kilocode}\" --rotate \"${AI_ROTATE_PROVIDERS:-kilocode,powerbrain,pollinations,isou}\" -q --preprompt 'Jawab sangat ringkas, padat, tanpa markdown berlebih, langsung ke solusi (konteks: Artix Linux dinit/labwc, Windows Pro/Dynamics AX 2012, IT Support).' \"$(cat /tmp/chant_ai_pos.in)\" </dev/null 2>/dev/null" into [raw_ap] or:
    run exec ["rm", "-f", [pr_tmp]] or skip
    exit 1
run exec ["rm", "-f", [pr_tmp]] or skip
cp_ans: replace "\r" with "" in [raw_ap]
show "[cp_ans]"
