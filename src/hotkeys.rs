#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Record,
    Play,
    Pause,
    Stop,
}
pub const ACTIONS: [Command; 4] = [
    Command::Record,
    Command::Play,
    Command::Pause,
    Command::Stop,
];

pub fn validate(keys: [u8; 4]) -> Result<(), String> {
    for (i, key) in keys.iter().enumerate() {
        if !(1..=24).contains(key) || (*key == 12 && i != 3) {
            return Err("Choose F1–F24. F12 is available for emergency stop only.".into());
        }
        if keys[..i].contains(key) {
            return Err(format!("F{key} is assigned twice."));
        }
    }
    Ok(())
}
#[cfg(any(windows, test))]
pub fn action(keys: [u8; 4], vk: u32) -> Option<Command> {
    keys.iter()
        .position(|&key| virtual_key(key) == vk)
        .map(|i| ACTIONS[i])
}
pub fn virtual_key(number: u8) -> u32 {
    0x6f + u32::from(number)
}
