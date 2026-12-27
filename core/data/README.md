# Core data

| File | What | Source and licence |
|---|---|---|
| `emoji.tsv` | Emoji shortcodes (`alias<TAB>emoji`, Unicode 15.0 and older, in Unicode order) for `:shortcode` suggestions | [gemoji](https://github.com/github/gemoji) `db/emoji.json`, MIT (`emoji-LICENSE.txt`) |
| `hinglish.txt` | About 3,900 romanized Hindi words with their usual spellings and verb forms, separated by spaces, for the spelling rules (D41, D61) | Written for this project; words the en_IN spell checker knows are left out |

Regenerate `emoji.tsv` from a newer `emoji.json` with the snippet in `core/src/emoji.rs`.
