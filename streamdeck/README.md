# OmniPulse for Stream Deck

Keys for OmniPulse: Play, Pause, Play / Pause, Next, Previous, Like, Favourite, Shuffle, Repeat,
Clear requests, Clear queue, Sets & podcasts (lets them in or keeps them out of the queue and autoplay),
Chatbot Action (runs one of the chatbot's actions, picked from OmniPulse's own list in its settings), and
Good transition / Bad transition (Seamless Mix feedback: the last transition rated; Bad means there's a better
way to mix that pair, not that it was a bad transition as such; logged with how it was
mixed in `%APPDATA%\OmniPulse\state\mix-feedback.jsonl`; nothing is logged without a press).
Smart Scene (WIP: checks your stream's category, then switches to the scene you've made for that game; pick which one
in its settings), Add This Game (press it while you're in a game: OmniPulse opens with that game picked, to set your stream's category
whenever it opens).
Open the Overlay (Single Monitor: OmniPulse over your game, or away again).
Games keys (they need the Suite on): Chat Games Break (starts a break, or stops the one running; lit while one's on),
Next Chat Game (plays a round now), End the Chat Game, Spin the Wheel, Name That Tune, and for Bumper Rally:
Start a Race (lit while a race is on), Open the Boost Window, Stop the Race and Pop Out the Race (its own window,
with buttons and Full Screen), and for Chat Pinball: Start Chat Pinball (lit while a game is on), Launch Chat Pinball
(hold it to pull the plunger back, let go to launch the ball), Stop Chat Pinball and Pop Out Chat Pinball.
Play / Pause, Like, Favourite, Shuffle, Repeat, Sets & podcasts, Chat Games Break, Start a Race and Start Chat Pinball light up to show what the app is doing.

## Install

1. In OmniPulse, open Settings > Streaming > Stream Deck & Remote and switch it on.
2. Install Node.js 20 or newer, then in this folder:

   ```
   cd com.shwylie.scclient.sdPlugin
   npm install
   ```

3. Quit the Stream Deck app, copy (or link) `com.shwylie.scclient.sdPlugin` into
   `%APPDATA%\Elgato\StreamDeck\Plugins\`, and start Stream Deck again. A link keeps it up to date:

   ```
   mklink /J "%APPDATA%\Elgato\StreamDeck\Plugins\com.shwylie.scclient.sdPlugin" "C:\dev\sc-client\streamdeck\com.shwylie.scclient.sdPlugin"
   ```

   (Or, with the Elgato CLI: `npm i -g @elgato/cli`, then `streamdeck link com.shwylie.scclient.sdPlugin`.)

4. Drag keys from the "OmniPulse" category.

There is nothing to set up in the plugin: OmniPulse writes its port and secret key to
`%APPDATA%\OmniPulse\remote.json` while Stream Deck control is on, and the plugin reads it on every press.
A key shows a warning triangle when the app isn't running or control is switched off.

## Without the plugin

Anything that can open a URL works too (Stream Deck's Website action in the background, Touch Portal,
AutoHotkey): copy the URL from Settings and change `action=` to any of the actions above
(`play`, `pause`, `toggle`, `next`, `previous`, `like`, `favourite`, `shuffle`, `repeat`,
`clear-requests`, `clear-queue`, `sets`, `mix-good`, `mix-bad`, `games-break`, `games-round`, `games-end`,
`wheel-spin`, `tune-start`, `rally-start`, `rally-boost`, `rally-stop`, `rally-popout`, `pinball-start`,
`pinball-pull`, `pinball-launch`, `pinball-stop`, `pinball-popout`; `pinball-pull` then `pinball-launch` is a held launch). `/state?key=...` answers with what's playing. It only listens on
this PC (127.0.0.1).
