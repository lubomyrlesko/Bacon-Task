# Visual waits (experimental)

The visual-wait prototype works with local screen pixels. No AI, internet
connection, screenshots sent to services, or additional packages are needed.

1. Open the sequence editor and add a saved macro, then add **Wait for image**.
2. Arrange the destination application as it will appear during playback.
3. Click **Capture in 4s**, then move the pointer over a distinctive, stationary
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

New documents are format version 2. Version 1 documents can still be opened;
visual waits require version 2. The Windows VK/scancode representation is
unchanged. Older builds cannot read a v2 document. Keep backups before saving.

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
