# Make a theme for SaveState

*For SaveState 4.0 or newer.*

A theme changes the colors of SaveState, and if you like also its icons. You
make it inside the program, with no code, and give it to somebody as one small
file.

![The editor of the themes](themes-editor.png)

## In the program

1. Open **Settings** (the gear at the top) and go to **Themes**.
2. Click the theme you want to start from, then **Create theme...**
3. Click a colored square and move the three sliders. The window changes while
   you move them. On the right you see where each color is used; click a piece
   there to change its color.
4. **See the window** shows the whole Home for a moment.
5. **Save theme**. Your theme is now in the list and on screen. Press **Save**
   in the settings to keep using it.

A small warning next to a color means that something would be hard to read.
You can save the theme anyway. If you end up with a theme nobody can read, a
button at the bottom of the window always takes you back.

## Share it

- **To give it away**: choose the theme, then **Export...** You get one
  `.json` file: send it as you like.
- **To add one you received**: **Import...**, then choose the file.

A theme can only change names, colors and the kind of icons. It cannot run
anything, open anything or touch your saves, whoever made it.

## Write the file by hand

You do not need this: the editor does it for you. This is a whole theme:

```json
{
  "format": 1,
  "id": "deep-forest",
  "name": "Deep forest",
  "author": "Your name",
  "base": "dark",
  "colors": {
    "window": "#14201a",
    "accent": "#e0a030"
  }
}
```

| Key | What it is |
|---|---|
| `format` | always `1` |
| `id` | small letters, digits and `-`, 40 at most |
| `name` | the name in the list, 40 characters at most |
| `author` | optional |
| `base` | `dark` or `light`: every color you leave out comes from there |
| `icons` | optional: `classic` (in color) or `line` (thin lines) |
| `colors` | the colors below, as `#rrggbb`. Leave out the ones you do not want to change |

| Color | In the editor | Where it is |
|---|---|---|
| `window` | Window | behind everything |
| `bar` | Title bar | the strip at the top |
| `surface` | Messages and menus | questions, menus, notifications |
| `field` | Lists and fields | the profiles, and where you write |
| `button` | Buttons | all but the green and the red ones |
| `text` | Text | names, titles, buttons |
| `mutedText` | Secondary text | dates, hints, the line at the bottom |
| `border` | Borders | around buttons and fields |
| `line` | Dividers | between the parts of the window |
| `accent` | Main color | the selected profile, the open section |
| `info` | Information | Backup, links, news |
| `ok` | All good | Restore, Save, what is on |
| `warning` | Warning | what needs attention |
| `danger` | Danger | deletions and errors |
| `glow` | Color of the light | optional: a light under the selected row |

SaveState works out all the other shades from these, and makes them lighter or
darker when a text would not be read.

**To try it**, use **Import...** After a change in the file, import it again
and choose **Replace**. When a color is wrong SaveState leaves it out and tells
you; the log says which one. A file over 32 KB is not read.

**To start from a real one**, export Dark, Light or OLED: the file has all
their colors.
