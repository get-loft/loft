def total(order):
    return sum(line["price"] * line["qty"] for line in order["lines"])
