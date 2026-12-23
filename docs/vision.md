# Visual waits (experimental)

The visual-wait prototype works with local screen pixels. No AI, internet
connection or screenshots sent to services are needed. Image rules require no
additional packages; text rules optionally use the local Tesseract CLI.

1. Open the sequence editor and add a saved macro, then add **Visual wait**.
2. Arrange the destination application as it will appear during playback.
3. Click **Image • 4s**, then move the pointer over a distinctive, stationary
   part of the desired screen. The reference samples a 96 × 64 physical pixel
   rectangle centered at the pointer. Keep Bacon Task away from that rectangle.
4. Choose a timeout (maximum 24 hours). After two matching samples, the next
   sequence block runs. A timeout or capture error stops playback.
5. Optionally add up to four **Watchers** to this wait block. Capture a template
   for each exceptional screen and choose a trusted, previously recorded
   recovery macro. During this visual wait, a watcher needs two matches before
   recovery. The recovery runs on the same worker, never concurrently with the
   main sequence. The goal is checked again afterward. Three recovery attempts
   per watcher per wait are allowed; another match stops the run.

Stop and pause use the original playback controller. Watchers are active during
their visual wait, not during other recorded actions or ordinary timed waits.
They are not a general desktop agent. Do not select sensitive screen content:
the sampled RGB values are stored in the local .bacon document, unencrypted.

Use the same resolution, scaling, monitor setup and application window
placement. Templates are position-specific and do not locate moved images.
On X11 this prototype accepts standard 32-bit TrueColor root images. On
Windows it samples the visible desktop. Exclusive fullscreen, screen locking,
occlusion and graphics drivers can prevent a match. Keep the target visible.
The reference is deliberately small; choose a distinctive image and confirm
that false positives do not trigger recovery. Use only a permitted automation
target.

New documents are format version 4. Versions 1–3 can still be opened;
visual waits require version 2, regional OCR requires version 3, and full-screen OCR
requires version 4. The Windows VK/scancode representation is unchanged.
Older builds cannot read a v4 document. Keep backups before saving.

## Optional OCR text conditions

Install Tesseract with English language data. On Ubuntu/Zorin:

```sh
sudo apt install tesseract-ocr tesseract-ocr-eng
tesseract --version
```

On Windows use an installer linked by the [Tesseract documentation](https://tesseract-ocr.github.io/tessdoc/Installation.html).
Install English data and either use the default Program Files/Tesseract-OCR
folder or add the installation directory to PATH.

For the visual wait target or any watcher, click **Text • 4s** and place the
pointer over the middle of the expected text. The 640 × 160 physical pixel
region is centered on the pointer (clamped to its monitor), and the program
shows the OCR result in its status line. Enter a distinctive expected phrase
(e.g. "LEVEL UP" without the changing level number). Matching is based on
consecutive complete words, ignoring case and punctuation. The method is
still approximate; changing fonts, shadows, animation and low contrast can
cause missed or wrong readings. A text condition can be mixed with image
conditions in the same wait. OCR is never run during ordinary macro recording
or playback; text conditions work only during visual waits.

### Full screen OCR

Choose **Full screen OCR • 4s** and place the cursor anywhere on the monitor
that will show the application. This records the entire monitor's coordinates,
not a small region. The label does not need to be visible while configuring:
enter the exact expected text afterward. The preview may show unrelated text if
the target is not visible yet. Unlike image templates, no screenshot is stored.

During a visual wait containing full-screen OCR, the scheduler waits three seconds
between polling sweeps. All full-screen rules on the same monitor share one
Tesseract read per sweep. Popups and the goal need a second fresh matching scan
before actions proceed; a possible popup takes priority. Screens larger than
1920 × 1080 are reduced proportionally for OCR. The full-screen scan uses
Tesseract's sparse text mode. Keep the intended monitor and game visible and
enable Hide during playback, as text in unrelated windows can trigger a match.
Recovery macros still use recorded coordinates; OCR does not locate click targets.

OCR sends an in-memory screenshot to a local Tesseract subprocess, with no
network or temporary screenshot files. Each OCR call is bounded to five
seconds and uses a single OpenMP thread. Emergency stop is checked between
OCR reads, not inside the native screenshot or OCR call. Missing Tesseract,
missing language data, or OCR failure stop the visual wait with an error.
Allow sufficient timeout when using several text rules.

## Verification to perform

- Build, lint and run tests on Windows and Linux X11.
- In an isolated desktop, capture a static pattern, wait for it, then repeat
  with a different image and confirm timeout.
- Test recovery in a disposable editor, and verify F12 during the wait and
  during recovery. Confirm repeat limit, image disappearance and subsequent
  continuation. Never test a recovery macro against an important file.
- Test in a real Zorin X11 session, including resolution changes, target
  occlusion and an accidental switch to unrelated windows.

This is a development prototype, not a claim that unattended operation or any
particular application has been verified.
