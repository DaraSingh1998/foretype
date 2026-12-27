#!/usr/bin/env python3
"""Writes eval/corpus-typos.jsonl: one typing mistake per line, for ft-replay --typos.

    python3 tools/make-typos.py > eval/corpus-typos.jsonl

Two sources, both reproducible (fixed seed):
- `en-*` and `hng-*`: words of eval/corpus.jsonl and eval/corpus-hinglish.jsonl with one slip
  of the fingers each (letters swapped, dropped, doubled, hit beside the right key or hit
  twice), in their own context. Slips that make another real word are left out.
- `common-*`: common English misspellings in sentences written for this evaluation.

Each line: `id`, `header`, `before` (the text up to the word), `typed`, `intended`. The last
part of the id is `dev` or `test`: thresholds were chosen on `dev` only.
"""
import json
import random
import re

ROOT = __file__.rsplit("/", 2)[0]
KEYS = ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
COMMON = [
    ("Please {} the file before you leave.", "recieve", "receive"),
    ("We will {} be there by six.", "definately", "definitely"),
    ("Can we meet {} at ten?", "tommorow", "tomorrow"),
    ("Can we move the call to {} morning?", "tommorrow", "tomorrow"),
    ("Keep the two invoices {} please.", "seperate", "separate"),
    ("Send it to my home {} instead.", "adress", "address"),
    ("I am not sure {} option is better.", "wich", "which"),
    ("The error {} again last night.", "occured", "occurred"),
    ("Wait {} the build is done.", "untill", "until"),
    ("This is {} for the release.", "neccessary", "necessary"),
    ("We can {} two more people.", "accomodate", "accommodate"),
    ("The staging {} is down again.", "enviroment", "environment"),
    ("She works for the {} now.", "goverment", "government"),
    ("I {} you try the new version.", "reccomend", "recommend"),
    ("Thanks for the quick {} of the draft.", "reveiw", "review"),
    ("My {} is coming over for dinner.", "freind", "friend"),
    ("I left early {} of the traffic.", "becuase", "because"),
    ("They sent {} feedback yesterday.", "thier", "their"),
    ("I really {} your help on this.", "apreciate", "appreciate"),
    ("Please check your {} for the dates.", "calender", "calendar"),
    ("It was a great {} for the team.", "oppurtunity", "opportunity"),
    ("Let me know if the {} changes.", "shedule", "schedule"),
    ("The {} is on the second floor.", "restaraunt", "restaurant"),
    ("I will be there at the {} of the month.", "begining", "beginning"),
    ("He was very {} to help us.", "wiling", "willing"),
    ("I think {} should review this first.", "somone", "someone"),
    ("There is no {} between the two plans.", "diference", "difference"),
    ("We need to {} the customers today.", "infrom", "inform"),
    ("Sorry for the {}, it was a long day.", "inconvinience", "inconvenience"),
    ("The new {} looks much better.", "desgin", "design"),
    ("I will {} the report tonight.", "finsh", "finish"),
    ("Can you share the {} from the meeting?", "mintues", "minutes"),
    ("The invoice was sent to the wrong {}.", "acount", "account"),
    ("We {} have the numbers by Friday.", "shoud", "should"),
    ("Please keep me {} about the visit.", "infromed", "informed"),
    ("It is a {} good idea.", "realy", "really"),
    ("I will send the {} over by noon.", "docuemnt", "document"),
    ("The {} was approved last week.", "buget", "budget"),
    ("Let us {} this on the call.", "discus", "discuss"),
    ("I am {} for the late reply.", "sory", "sorry"),
]


def neighbours(c):
    for row in KEYS:
        i = row.find(c)
        if i >= 0:
            return [row[j] for j in (i - 1, i + 1) if 0 <= j < len(row)]
    return []


def slip(word, rng):
    """`word` with one slip after its first letter."""
    kind = rng.choices(["swap", "drop", "double", "near", "extra"], [30, 25, 15, 20, 10])[0]
    i = rng.randrange(1, len(word))
    if kind == "swap" and i + 1 < len(word):
        return word[:i] + word[i + 1] + word[i] + word[i + 2 :]
    if kind == "drop":
        return word[:i] + word[i + 1 :]
    if kind == "double":
        return word[:i] + word[i] + word[i:]
    near = neighbours(word[i])
    if near and kind == "near":
        return word[:i] + rng.choice(near) + word[i + 1 :]
    if near and kind == "extra":
        return word[: i + 1] + rng.choice(near) + word[i + 1 :]
    return word


def main():
    rng = random.Random(20261227)
    known = {w.strip().lower() for w in open("/usr/share/dict/words", encoding="utf-8")}
    docs = {}
    for lang, name in (("en", "corpus.jsonl"), ("hng", "corpus-hinglish.jsonl")):
        docs[lang] = [json.loads(line) for line in open(f"{ROOT}/eval/{name}", encoding="utf-8") if line.strip()]
        for d in docs[lang]:
            known.update(w.lower() for w in re.findall(r"[A-Za-z]+", d["text"]))
    # Another usual spelling of a Hindi word ("acha" for "achha") is no slip.
    for line in open(f"{ROOT}/core/data/hinglish.txt", encoding="utf-8"):
        known.update([] if line.startswith("#") else line.split())
    for lang, every in (("en", 11), ("hng", 5)):
        for di, d in enumerate(docs[lang]):
            words = [m for m in re.finditer(r"(?<![\w'’-])[a-z]{3,}(?![\w'’-])", d["text"]) if m.start() >= 12]
            for n, m in enumerate(words[rng.randrange(every) :: every]):
                for _ in range(20):
                    typed = slip(m.group(), rng)
                    # A slip in the last letter only shows once the word is over.
                    if typed != m.group() and typed not in known:
                        half = "dev" if di % 2 == 0 else "test"
                        emit(f"{lang}-{d['id']}-{n}-{half}", d["header"], d["text"][: m.start()], typed, m.group())
                        break
    for i, (sentence, typed, intended) in enumerate(COMMON):
        half = "dev" if i % 2 == 0 else "test"
        emit(f"common-{i}-{half}", "An email written in Mail:\n\n", sentence.split("{}")[0], typed, intended)


def emit(id, header, before, typed, intended):
    print(json.dumps({"id": id, "header": header, "before": before, "typed": typed, "intended": intended}, ensure_ascii=False))


main()
