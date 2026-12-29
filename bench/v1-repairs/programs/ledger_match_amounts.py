"""Check the amounts and acquisition order of matched sales against Ledger."""
import json
from pathlib import Path
import sys
from ledger_lot_checks import digest, evidence, run


def cases():
    # The second lot predates the first even though it was posted later.
    for opening in ("2 XYZ {$4} [2023/09/02]", "2 XYZ @ $4", "2 XYZ {=$4} [2023/09/02]",
                    "2 XYZ {$4} (tom)", "2 XYZ {$4}"):
        for sale, cash in (("-1 XYZ @ $10", 10), ("-3 XYZ @ $10", 30), ("-6 XYZ @ $10", 60),
                           ("-3 XYZ @@ $30", 30), ("-2.5 XYZ @@ $25", 25)):
            source = f"""2024/01/01 Buy
    Assets:Fund    {opening}
    Assets:Cash    $-8

2024/01/02 Buy
    Assets:Fund    3 XYZ {{$8}} [2023/09/01]
    Assets:Cash    $-24

2024/02/01 Sell
    Assets:Fund    {sale}
    Assets:Cash    ${cash}
    Income:Gain
""".encode()
            for policy in ("fifo", "lifo"):
                for command in ("bal --lots Assets:Fund", "bal Income:Gain", "reg --lots Assets:Fund"):
                    yield "cash", source, ["--lot-matching", policy, *command.split()]

    for lot in ("2 ABC {$4} [2023/05/01]", "2 ABC @ $4", "2 ABC {=$4} [2023/05/01]",
                "2 ABC {4 EUR} [2023/05/01]", "2 ABC {$4} (L1)", "2 ABC {$4} [2023/05/01] (X)"):
        cost, price = ("-8 EUR", "10 EUR") if "EUR" in lot else ("$-8", "$10")
        source = f"""2024/01/01 Buy
    Assets:Fund    {lot}
    Assets:Cash    {cost}

2024/03/05 Sell
    Assets:Fund    -1 ABC @ {price}
    Assets:Cash    {price}
    Income:Gain
""".encode()
        for flags in ("--lots", "--lots-actual", "--lots-fifo", "--lot-dates", "--lot-prices",
                      "--lots --date-format %d-%m-%Y", "--lots --date-format %y-%b-%d"):
            yield "identity", source, ["--lot-matching", "fifo", "bal", "Assets:Fund", *flags.split()]

    start = "2024/01/01 Buy A\n    A    2 XYZ {$4}\n    C    $-8\n\n"
    buy = start+"2024/01/02 Buy B\n    A    3 XYZ {$8}\n    C    $-24\n\n"

    def sell(day):
        return f"2024/02/0{day} Sell\n    A    -1 XYZ @ $10\n    C    $10\n    I\n"

    for label, source in (
        ("transfer", buy+"2024/02/01 Transfer\n    A    -3 XYZ\n    D\n\n"+
         "2024/02/02 Sell\n    D    -1 XYZ @ $11\n    C    $11\n    I\n"),
        ("zero", "2023/11/01 Zero\n    A    0 XYZ {$8}\n    C    $0\n\n"+buy+sell(1)),
        ("inferred", buy.replace("2 XYZ {$4}", "2 XYZ")+sell(1)),
        ("date", buy.replace("{$4}", "{$4} [2023/02/01]")+"\n".join(sell(i) for i in (1, 2, 3))),
    ):
        for policy in ("fifo", "lifo"):
            for command in ("bal I", "bal --lots --flat", "reg A --lots"):
                yield label, source.encode(), ["--lot-matching", policy, "--date-format", "%d-%m-%Y", *command.split()]
    for data in ("P 2023/01/01 USD 10 XYZ\n"+start, start.replace("{$4}", "{$4}  ; [2023/01/02]")):
        yield "quotes", data.encode(), ["prices"]
    for price,total in (("4.123456789","12.370370367"), ("0.000000001","0.000000003")):
        yield "quotes", f"2024/01/01 Buy A\n    A    3 XYZ {{${price}}}\n    C    $-{total}\n".encode(), ["prices"]


    # A zero scalar disappears before a second commodity enters the
    # balance. Once the balance has two components the zero lot survives.
    gift = "    B    5 XYZ {$10} [2023/01/01]\n"
    offset = "    Gift    -5 XYZ {$10} [2023/01/01]\n"
    sale = "    A    -2 XYZ @ $10\n"
    cash = "    C    $20\n"
    for legs in (gift+sale+offset+cash, gift+offset+sale+cash, offset+sale+gift+cash):
        data = (start+"2024/06/01 Gift and sale\n"+legs+"    Income\n").encode()
        for policy in ("none", "fifo", "lifo"):
            yield "generated", data, ["--lot-matching", policy, "print", "--generated"]


def main(candidate, reference, output):
    env = {"LC_ALL": "C", "TZ": "America/Chicago", "PATH": "/usr/bin:/bin"}
    rows = []
    for group, data, args in cases():
        command = ["--args-only", "--columns=80", "-f", "-", *args]
        expected = run(reference, command, data, env)
        actual = run(candidate, command, data, env)
        if expected[0] or expected[2] or (not expected[1] and group != "transfer"):
            raise ValueError((data, args, expected))
        if actual != expected:
            print(len(rows), data, args, expected, actual)
        rows.append(dict(group=group, input=digest(data), args=args, reference=evidence(expected),
                         candidate=evidence(actual), match=actual == expected))
    with output.open("x") as out:
        json.dump(rows, out, indent=2)
        out.write("\n")
    print("matching", sum(r["match"] for r in rows), "/", len(rows))
    return int(len(rows) != 229 or not all(r["match"] for r in rows))


if __name__ == "__main__":
    sys.exit(main(*(Path(s).resolve() for s in sys.argv[1:])))
