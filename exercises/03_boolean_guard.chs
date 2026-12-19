# Exercise 03: Explicit Boolean Guard (E003)
# Fix: Compare explicitly with `if [count] > 0:`.
count: 3
if [count]:
    show "positive"
