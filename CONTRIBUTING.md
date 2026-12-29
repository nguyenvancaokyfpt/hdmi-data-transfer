# Contributing

Bug reports and pull requests are welcome in English or Vietnamese.

## Reporting a problem

Please include the graphics card, the capture card (USB ID if you know it), the phone model with its Android version, and
the message shown by each app.

## Making a change

1. See [Building](README.md#building) for the tools you need.
2. Run the tests: `cargo test -p hdmi-data-core -p hdmi-data-link -p hdmi-data-receiver -p hdmi-data`.
3. Write code, comments and commit messages in English. Start commit subjects with a verb, such as "Fix reconnecting after an unplug".
4. Changes to the frame format or the two-way link must be made on both sides, since the two apps have to understand each other.

Never write to the capture card's flash memory. Registers in RAM are enough and reset when the card is unplugged.

## Translations

English is the source language.

| Where | English | Vietnamese |
|---|---|---|
| PC app | Text inside `tr("…")` and `tr!("…")` | `apps/desktop/src/i18n/vi.rs` |
| Android app | `apps/android/app/src/main/res/values/strings.xml` | `apps/android/app/src/main/res/values-vi/strings.xml` |
| README | `README.md` | `README.vi.md` |
| User guide | `docs/user-guide.html` | `docs/user-guide.vi.html` |

A test fails if a text in the PC app has no Vietnamese translation.
