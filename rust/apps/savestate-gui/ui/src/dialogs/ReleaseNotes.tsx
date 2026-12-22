// ReleaseNotes.tsx — draws the notes of a release (common/markdown.ts). No
// HTML of the text is ever used; a link opens in the browser.

import { Fragment, useMemo, type ReactNode } from "react";
import { type Block, type Inline, parseNotes } from "../common/markdown";

type Open = (url: string) => void;

function inline(parts: Inline[], open: Open): ReactNode {
  return parts.map((part, index) => {
    const key = `${index}-${part.type}`;
    switch (part.type) {
      case "text":
        return <Fragment key={key}>{part.text}</Fragment>;
      case "code":
        return <code key={key}>{part.text}</code>;
      case "bold":
        return <b key={key}>{inline(part.children, open)}</b>;
      case "italic":
        return <i key={key}>{inline(part.children, open)}</i>;
      default:
        // The address in the tooltip: the words of a link can say anything.
        return (
          <span
            key={key}
            className="notes-link"
            role="link"
            tabIndex={0}
            title={part.url}
            onClick={() => open(part.url)}
            onKeyDown={(event) => event.key === "Enter" && open(part.url)}
          >
            {inline(part.children, open)}
          </span>
        );
    }
  });
}

function block(item: Block, key: string, open: Open): ReactNode {
  switch (item.type) {
    case "heading":
      return (
        <div key={key} className={`notes-heading level-${Math.min(3, item.level)}`}>
          {inline(item.children, open)}
        </div>
      );
    case "item":
      return (
        <div key={key} className="notes-item" style={{ marginLeft: 6 + item.depth * 18 }}>
          <span className="notes-mark">{item.mark}</span>
          <span>{inline(item.children, open)}</span>
        </div>
      );
    case "code":
      return <pre key={key}>{item.text}</pre>;
    case "line":
      return <hr key={key} />;
    default:
      return (
        <div key={key} className={item.type === "quote" ? "notes-quote" : "notes-paragraph"}>
          {inline(item.children, open)}
        </div>
      );
  }
}

export function ReleaseNotes({ notes, onOpen }: { notes: string; onOpen: Open }) {
  const blocks = useMemo(() => parseNotes(notes), [notes]);
  return <>{blocks.map((item, index) => block(item, `${index}-${item.type}`, onOpen))}</>;
}
