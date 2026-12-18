# Data-oriented encapsulation and UFCS method chaining (zero classes, zero vtables).

# Creates an immutable account state map with initial balance.
# @param initial Initial balance (>= 0)
# @return Account state map
# @pure
task new_account(initial: NUMBER) -> MAP<TEXT, NUMBER>:
    mut acc: map of NUMBER
    mut bal: NUMBER = [initial]
    if [bal] < 0:
        bal = 0
    set acc["balance"] = [bal]
    set acc["tx"] = 0
    return [acc]

# Returns a new account map with amount deposited (ignores non-positive amounts).
# @param acc Account state map
# @param amount Deposit amount (> 0)
# @return Updated account state map
# @pure
task deposit(acc: MAP<TEXT, NUMBER>, amount: NUMBER) -> MAP<TEXT, NUMBER>:
    get [acc]["balance"] or 0 -> [bal]
    get [acc]["tx"] or 0 -> [tx]
    if [amount] <= 0:
        return [acc]
    mut next_acc: map of NUMBER
    set next_acc["balance"] = [bal] + [amount]
    set next_acc["tx"] = [tx] + 1
    return [next_acc]

# Returns a new account map with amount withdrawn if funds are sufficient.
# @param acc Account state map
# @param amount Withdrawal amount (> 0)
# @return Updated account state map
# @pure
task withdraw(acc: MAP<TEXT, NUMBER>, amount: NUMBER) -> MAP<TEXT, NUMBER>:
    get [acc]["balance"] or 0 -> [bal]
    get [acc]["tx"] or 0 -> [tx]
    if [amount] <= 0 or [amount] > [bal]:
        return [acc]
    mut next_acc: map of NUMBER
    set next_acc["balance"] = [bal] - [amount]
    set next_acc["tx"] = [tx] + 1
    return [next_acc]

# Reads the current balance from an account map.
# @param acc Account state map
# @return Current balance
# @pure
task balance(acc: MAP<TEXT, NUMBER>) -> NUMBER:
    get [acc]["balance"] or 0 -> [bal]
    return [bal]

acct_start: call new_account(100)
acct_final: acct_start.deposit(500).withdraw(200)
final_bal: acct_final.balance()
show "Final balance: [final_bal]"
