# Chant V0.3 Safe File I/O & Command Output Capture Demo

demo_path: "/tmp/chant_v03_demo.txt"

write "alpha\nbeta\n" to [demo_path] or stop "Failed to write file"
append "gamma\n" to [demo_path] or stop "Failed to append file"

read text from [demo_path] into [raw_body] or stop "Failed to read text"
show "File bytes captured cleanly."

read lines from [demo_path] into [lines] or stop "Failed to read lines"
calc count of [lines] -> [line_count]
show "Read [line_count] line(s) from [demo_path]:"

each line in [lines]:
    show " - [line]"

capture text from "uname -s" into [os_name] or stop "Failed to capture uname"
show "Host kernel: [os_name]"

capture lines from "printf 'one\ntwo\n'" into [captured] or stop "Failed to capture lines"
each item in [captured]:
    show " * captured: [item]"
