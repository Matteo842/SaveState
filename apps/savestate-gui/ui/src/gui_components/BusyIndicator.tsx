// BusyIndicator.tsx — the bar at the bottom while SaveState works (3.x
// gui_components/busy_indicator.py): a small snake that eats apples and
// grows. It says "still working", not how much is left. It fills what the
// text of the status line leaves free.

import { useEffect, useRef } from "react";

const TICK_MS = 70;
const PULSE_MS = 50;
const PULSE_STEPS = 24;
const FIRST_LENGTH = 3;
/** The apple is not there for a moment after each bite. */
const APPLE_WAIT = 8;
const GAP = 2;

export interface Snake {
  /** The column of the head; below 0 it is still coming in. */
  head: number;
  length: number;
  /** Ticks before the apple comes back. */
  wait: number;
  /** The snake is as long as the bar: the whole bar pulses (the step), then it starts again. */
  pulse: number | null;
}

export const FIRST_SNAKE: Snake = { head: 0, length: FIRST_LENGTH, wait: 0, pulse: null };

/** One tick later, on a bar of `columns` squares: the apple is in the last one. */
export function nextSnake(snake: Snake, columns: number): Snake {
  if (snake.pulse !== null) return snake.pulse + 1 >= PULSE_STEPS ? FIRST_SNAKE : { ...snake, pulse: snake.pulse + 1 };
  const wait = Math.max(0, snake.wait - 1);
  if (snake.head < columns - 1) return { ...snake, head: snake.head + 1, wait };
  // On the apple: one square longer, and again from the left.
  const length = snake.length + 1;
  if (length > columns - 1) return { ...snake, pulse: 0 };
  return { head: 0, length, wait: APPLE_WAIT, pulse: null };
}

function draw(canvas: HTMLCanvasElement, snake: Snake, columns: number, size: number) {
  const pen = canvas.getContext("2d");
  if (!pen) return;
  const style = getComputedStyle(canvas);
  const color = (name: string) => style.getPropertyValue(`--busy-${name}`).trim();
  const scale = window.devicePixelRatio || 1;
  const width = canvas.clientWidth;
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(canvas.clientHeight * scale);
  pen.scale(scale, scale);
  const colors = { empty: color("empty"), lit: color("lit"), dim: color("dim"), head: color("head"), apple: color("apple") };
  for (let column = 0; column < columns; column += 1) {
    const behind = (snake.head - column + columns) % columns;
    let fill = colors.empty;
    if (snake.pulse !== null) fill = Math.floor(snake.pulse / 4) % 2 === 0 ? colors.lit : colors.dim;
    else if (column === snake.head) fill = colors.head;
    else if (column < snake.head && behind < snake.length) fill = colors.lit;
    else if (column === columns - 1 && snake.wait === 0) fill = colors.apple;
    pen.fillStyle = fill;
    pen.fillRect(1 + column * (size + GAP), 1, size, size);
  }
}

export function BusyIndicator() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let snake = FIRST_SNAKE;
    let timer: ReturnType<typeof setTimeout>;
    const tick = () => {
      const bar = canvas.current;
      if (bar) {
        const size = Math.max(1, bar.clientHeight - 2);
        const columns = Math.max(FIRST_LENGTH + 2, Math.floor((bar.clientWidth - 2 + GAP) / (size + GAP)));
        // The window became narrower.
        if (snake.head >= columns) snake = FIRST_SNAKE;
        draw(bar, snake, columns, size);
        snake = nextSnake(snake, columns);
      }
      timer = setTimeout(tick, snake.pulse === null ? TICK_MS : PULSE_MS);
    };
    tick();
    return () => clearTimeout(timer);
  }, []);
  return <canvas ref={canvas} className="busy-indicator" aria-hidden="true" />;
}
