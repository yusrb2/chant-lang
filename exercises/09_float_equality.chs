# Exercise 09: Direct Float Equality Guard (W014)
# Fix: Replace `==` with an epsilon tolerance check.
a: NUMBER = 0.1 + 0.2
b: NUMBER = 0.3
if [a] == [b]:
    show "equal"
