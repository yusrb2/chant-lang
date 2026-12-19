# Exercise 01: No Implicit Coercion (E001)
# Fix: Convert `port_str` with `to number [port_str] -> [port] or stop "bad port"`.
port: "8080"
calc next = [port] + 1
show "[next]"
