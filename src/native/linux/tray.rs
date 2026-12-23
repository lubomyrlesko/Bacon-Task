use super::*;
pub struct Tray(pub u32);
impl Tray {
    pub fn dock(c: &RustConnection, r: u32) -> ResultX<Self> {
        let i = c
            .setup()
            .roots
            .iter()
            .position(|s| s.root == r)
            .ok_or("Missing screen")?;
        let owner = c
            .get_selection_owner(atom(c, &format!("_NET_SYSTEM_TRAY_S{i}"))?)?
            .reply()?
            .owner;
        if owner == 0 {
            return Err("No XEmbed tray".into());
        }
        let w = c.generate_id()?;
        c.create_window(
            0,
            w,
            r,
            0,
            0,
            24,
            24,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(0x261d27)
                .event_mask(
                    EventMask::EXPOSURE | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY,
                ),
        )?
        .check()?;
        let info = atom(c, "_XEMBED_INFO")?;
        c.change_property32(PropMode::REPLACE, w, info, info, &[0, 1])?;
        c.change_property8(
            PropMode::REPLACE,
            w,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"Bacon Task",
        )?;
        let event = ClientMessageEvent::new(
            32,
            owner,
            atom(c, "_NET_SYSTEM_TRAY_OPCODE")?,
            [0, 0, w, 0, 0],
        );
        c.send_event(false, owner, EventMask::NO_EVENT, event)?
            .check()?;
        Ok(Self(w))
    }
    pub fn paint(&self, c: &RustConnection) -> ResultX<()> {
        let g = c.get_geometry(self.0)?.reply()?;
        let side = g.width.min(g.height).clamp(1, 64);
        if g.depth != 24 {
            return Ok(());
        }
        let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/logo.png"))?;
        let mut pixels = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let i = ((u32::from(y) * icon.height / u32::from(side)) * icon.width
                    + u32::from(x) * icon.width / u32::from(side)) as usize
                    * 4;
                let a = &icon.rgba[i..i + 4];
                pixels.extend_from_slice(if a[3] < 128 {
                    &[39, 29, 38, 0]
                } else {
                    &[a[2], a[1], a[0], 0]
                });
            }
        }
        let gc = c.generate_id()?;
        c.create_gc(gc, self.0, &CreateGCAux::new())?;
        c.put_image(
            ImageFormat::Z_PIXMAP,
            self.0,
            gc,
            side,
            side,
            0,
            0,
            0,
            24,
            &pixels,
        )?;
        c.free_gc(gc)?;
        c.flush()?;
        Ok(())
    }
}
