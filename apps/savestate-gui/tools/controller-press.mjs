// Presses the buttons of the pretended controller of a sandbox (debug builds
// only, src/controller.rs `fake`): writes <sandbox>/fake-controller.txt.
//
//   pnpm sandbox:press A              one press
//   pnpm sandbox:press Down*3 A       three times down, then A
//   pnpm sandbox:press LB+A           two buttons together
//   pnpm sandbox:press hold:LT A release
//   pnpm sandbox:press unplug | plug  the controller goes away, comes back
//   pnpm sandbox:press 500            waits half a second
//
// Up, Down, Left and Right are the arrows; Stick-Up and so on the stick.
// The window uses this file only if it is there when it starts: run
// `pnpm sandbox:press plug` once before. --sandbox <dir> is another sandbox.

import { existsSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as wait } from "node:timers/promises";

// The window reads every 33 ms: a press and a pause must be longer.
const PRESS_MS = 100;
const PAUSE_MS = 120;

const words = process.argv.slice(2);
let sandbox = join(dirname(fileURLToPath(import.meta.url)), "../../../target/gui-sandbox");
const option = words.indexOf("--sandbox");
if (option >= 0) sandbox = resolve(words.splice(option, 2)[1] ?? "");
if (!existsSync(join(sandbox, "SAVESTATE-SANDBOX.txt"))) {
  console.error(`Not a sandbox: ${sandbox}`);
  process.exit(1);
}
if (words.length === 0) {
  console.error("Which buttons? For example: pnpm sandbox:press Down*3 A");
  process.exit(1);
}

const names = (text) =>
  text
    .split("+")
    .map((name) => (["Up", "Down", "Left", "Right"].includes(name) ? `D-${name}` : name))
    .join(" ");
let held = "";
const write = (text) => writeFileSync(join(sandbox, "fake-controller.txt"), text);

for (const word of words) {
  if (/^\d+$/.test(word)) {
    await wait(Number(word));
  } else if (word === "unplug") {
    write("unplugged");
  } else if (word === "plug" || word === "release") {
    held = "";
    write("");
    await wait(PAUSE_MS);
  } else if (word.startsWith("hold:")) {
    held = names(word.slice(5));
    write(held);
    await wait(PAUSE_MS);
  } else {
    const [buttons, times] = word.split("*");
    for (let at = 0; at < Number(times ?? 1); at += 1) {
      write(`${held} ${names(buttons)}`);
      await wait(PRESS_MS);
      write(held);
      await wait(PAUSE_MS);
    }
  }
}
