// The smallest application made with Electron: the page of the trial in a
// window of its own.
const { app, BrowserWindow, Menu } = require('electron');
const [profile, page] = process.argv.slice(-2);
app.setPath('userData', profile);
app.commandLine.appendSwitch('mute-audio');
// As for the browsers: see `trial.rs`.
app.commandLine.appendSwitch('disable-features', 'CalculateNativeWinOcclusion');
app.whenReady().then(() => {
  Menu.setApplicationMenu(null);
  new BrowserWindow({ x: 40, y: 40, width: 860, height: 820 }).loadURL(page);
});
