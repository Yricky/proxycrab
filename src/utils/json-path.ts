export type JsonPathSegment = { key: string } | { index: number };

export interface JsonPathMatch {
  segments: JsonPathSegment[];
  displayPath: string;
}

interface Region {
  start: number;
  end: number;
  path: JsonPathSegment[];
  depth: number;
}

const IDENTIFIER = /^[A-Za-z_$][A-Za-z0-9_$]*$/;

function formatSegment(segment: JsonPathSegment): string {
  return "key" in segment
    ? IDENTIFIER.test(segment.key)
      ? `.${segment.key}`
      : `[${JSON.stringify(segment.key)}]`
    : `[${segment.index}]`;
}

export function formatJsonPath(segments: readonly JsonPathSegment[]): string {
  return `$${segments.map(formatSegment).join("")}`;
}

/** Locate the deepest JSON value containing the cursor, preserving key/index positions. */
export function jsonPathAtOffset(text: string, offset: number): JsonPathMatch | null {
  const length = text.length;
  let pos = 0;
  const regions: Region[] = [];
  const invalid = new Error("invalid JSON");

  const skipWhitespace = (): void => {
    while (pos < length) {
      const code = text.charCodeAt(pos);
      if (code === 0x20 || code === 0x09 || code === 0x0a || code === 0x0d) pos++;
      else break;
    }
  };

  const parseString = (): string => {
    if (text[pos] !== '"') throw invalid;
    const start = pos++;
    while (pos < length) {
      const char = text[pos]!;
      if (char === '"') {
        pos++;
        try {
          return JSON.parse(text.slice(start, pos)) as string;
        } catch {
          throw invalid;
        }
      }
      if (char === "\\") {
        pos++;
        if (pos >= length) throw invalid;
        const escape = text[pos]!;
        if (escape === "u") {
          pos++;
          for (let i = 0; i < 4; i++) {
            if (pos >= length || !/[0-9a-fA-F]/.test(text[pos]!)) throw invalid;
            pos++;
          }
        } else if ('"\\/bfnrt'.includes(escape)) {
          pos++;
        } else {
          throw invalid;
        }
        continue;
      }
      if (char.charCodeAt(0) < 0x20) throw invalid;
      pos++;
    }
    throw invalid;
  };

  const parseNumber = (): void => {
    if (text[pos] === "-") pos++;
    if (text[pos] === "0") {
      pos++;
    } else if (/[1-9]/.test(text[pos] ?? "")) {
      pos++;
      while (/[0-9]/.test(text[pos] ?? "")) pos++;
    } else {
      throw invalid;
    }
    if (text[pos] === ".") {
      pos++;
      if (!/[0-9]/.test(text[pos] ?? "")) throw invalid;
      while (/[0-9]/.test(text[pos] ?? "")) pos++;
    }
    if (text[pos] === "e" || text[pos] === "E") {
      pos++;
      if (text[pos] === "+" || text[pos] === "-") pos++;
      if (!/[0-9]/.test(text[pos] ?? "")) throw invalid;
      while (/[0-9]/.test(text[pos] ?? "")) pos++;
    }
  };

  const expectLiteral = (literal: string): void => {
    if (text.slice(pos, pos + literal.length) !== literal) throw invalid;
    pos += literal.length;
  };

  const parseValue = (path: JsonPathSegment[], depth: number): void => {
    skipWhitespace();
    const start = pos;
    const char = text[pos];
    if (char === undefined) throw invalid;
    if (char === "{") {
      pos++;
      skipWhitespace();
      if (text[pos] === "}") {
        pos++;
      } else {
        while (true) {
          skipWhitespace();
          const keyStart = pos;
          const key = parseString();
          const keyEnd = pos;
          const childPath = [...path, { key }];
          regions.push({ start: keyStart, end: keyEnd, path: childPath, depth: depth + 1 });
          skipWhitespace();
          if (text[pos] !== ":") throw invalid;
          pos++;
          parseValue(childPath, depth + 1);
          skipWhitespace();
          if (text[pos] === ",") {
            pos++;
            continue;
          }
          if (text[pos] === "}") {
            pos++;
            break;
          }
          throw invalid;
        }
      }
    } else if (char === "[") {
      pos++;
      skipWhitespace();
      if (text[pos] === "]") {
        pos++;
      } else {
        let index = 0;
        while (true) {
          parseValue([...path, { index }], depth + 1);
          index++;
          skipWhitespace();
          if (text[pos] === ",") {
            pos++;
            continue;
          }
          if (text[pos] === "]") {
            pos++;
            break;
          }
          throw invalid;
        }
      }
    } else if (char === '"') {
      parseString();
    } else if (char === "t") {
      expectLiteral("true");
    } else if (char === "f") {
      expectLiteral("false");
    } else if (char === "n") {
      expectLiteral("null");
    } else {
      parseNumber();
    }
    regions.push({ start, end: pos, path, depth });
  };

  try {
    parseValue([], 0);
    skipWhitespace();
    if (pos !== length) return null;
  } catch {
    return null;
  }

  const targetOffset = Number.isFinite(offset)
    ? Math.max(0, Math.min(length, Math.floor(offset)))
    : 0;
  let best: Region | null = null;
  for (const region of regions) {
    if (targetOffset < region.start || targetOffset > region.end) continue;
    if (
      !best ||
      region.depth > best.depth ||
      (region.depth === best.depth && region.end - region.start < best.end - best.start)
    ) {
      best = region;
    }
  }
  const segments = best ? best.path : [];
  return { segments, displayPath: formatJsonPath(segments) };
}
