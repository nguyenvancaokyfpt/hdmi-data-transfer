# Changelog

This project follows [Semantic Versioning](https://semver.org).

## 1.2.0-beta.2 (2027-01-01)

Update both apps. This version has not been run with a real capture card yet. Please report how it works.

### Added

- The Claude tab shows how much of the 5-hour and 7-day usage limits is used and when they reset. Update the phone app too.
- Cards with the MS2130S chip, built from public documentation and not yet tried on a real card.

### Fixed

- The PC app recognises MS2130 cards whose display is named "HDMI TO USB" instead of MACROSILICON.
- The phone app checks the card's chip before sending it any command. **Do not connect an MS2130S card to version 1.2.0-beta.1 or older:** they send commands that this chip can take as a write to its flash memory, which may damage the card.

## 1.2.0-beta.1 (2026-12-30)

Intel and AMD support has only been tested against stand-in drivers. Please report how it works on your PC.

### Added

- Claude Code over HDMI on PCs with Intel (12th generation Core or newer) and AMD graphics.
- **Copy details** and **Open report page** in the PC app's settings, for reporting hardware problems.

### Fixed

- An error reading the card's display stays on screen instead of flickering.

## 1.1.0 (2026-12-29)

### Added

- Claude Code on the PC can use the phone's network over the HDMI cable, with one-time pairing, encryption and live monitoring in both apps.
- English and Vietnamese in both apps, the README and the user guide.
- Settings in the PC app: language, card display, Claude reconnection and working folder.
- Opening the PC app a second time hands the files to the window that is already open.

### Changed

- The card's display stays at 640×480, so the screens no longer go black every time the PC app opens or closes.
- English is now the default language of the apps and the source code.

## 1.0.0

### Added

- File transfer from Windows to Android over HDMI with an MS2130 capture card.
- Lossless pixel mode, RaptorQ fountain code and SHA-256 verification.
- Background receiving, save folder, screen and brightness settings on the phone.
