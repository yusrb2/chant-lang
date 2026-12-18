# Aggregates structured HTTP/IP log frequencies using `extract` and `MAP<TEXT, NUMBER>`.
# Usage: log_extract_map <logfile>

arg 1 -> [log_path] or stop "Usage: log_extract_map <logfile>"
read lines from [log_path] -> [rows] or stop "Cannot read log file"

mut ip_hits = map of NUMBER
mut code_hits = map of NUMBER
mut total_matched: 0

each row in [rows]:
    extract "IP={ip} status={code}" from [row] -> [fields] or:
        skip
    total_matched += 1
    get fields["ip"] or "unknown" -> [ip]
    get fields["code"] or "000" -> [code]
    get ip_hits[[ip]] or 0 -> [cur_ip]
    calc [cur_ip] + 1 -> [next_ip]
    set ip_hits[[ip]] = [next_ip]
    get code_hits[[code]] or 0 -> [cur_code]
    calc [cur_code] + 1 -> [next_code]
    set code_hits[[code]] = [next_code]

calc count of [ip_hits] -> [unique_ips]
show "Matched [total_matched] records across [unique_ips] unique IPs:"

each ip in [ip_hits]:
    get ip_hits[[ip]] or 0 -> [hits]
    show "  IP [ip]: [hits]"

each code in [code_hits]:
    get code_hits[[code]] or 0 -> [count]
    show "  HTTP [code]: [count]"
