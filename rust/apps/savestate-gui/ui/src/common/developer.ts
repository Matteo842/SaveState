// developer.ts — developer mode (the long press on the log button), for the
// few places of the page that show more with it.

let on = false;

export function developerMode(): boolean {
  return on;
}

export function setDeveloperMode(value: boolean): void {
  on = value;
}
