/** 去 AI 味主题（minimal）：把 emoji 换成单色线性图标（lucide），仅在 minimal 主题生效。
 *  做法：文本节点里命中 emoji 时包一层 <span class="emi" style="--emi:url(...)">，
 *  CSS 在 [data-theme="minimal"] 下把原字形隐藏、用 mask 画出图标；其它主题看到的仍是原 emoji。
 */
import {
  Book, BookOpen, ChartColumn, CircleCheck, CircleX, Clapperboard, ClipboardList, Crown, Egg, Film,
  Gamepad2, Ghost, Gift, House, MessageCircle, MessagesSquare, Moon, Music, PencilLine, PenLine,
  PowerOff, Radio, Rocket, Save, ScrollText, Settings, Smartphone, Sparkles, Star, Stars, Sun,
  Target, TreePalm, Trophy, Tv, Unlock, User, UserRound, WifiOff,
} from "lucide";

const MAP: Record<string, unknown> = {
  "🥚": Egg,
  "🚫": WifiOff,
  "🚀": Rocket,
  "😴": Moon,
  "🔓": Unlock,
  "📺": Tv,
  "📱": Smartphone,
  "📡": Radio,
  "📝": PencilLine,
  "📜": ScrollText,
  "📚": BookOpen,
  "📕": Book,
  "📋": ClipboardList,
  "📊": ChartColumn,
  "💾": Save,
  "💬": MessageCircle,
  "👻": Ghost,
  "👧": UserRound,
  "👤": User,
  "👑": Crown,
  "🐧": MessagesSquare,
  "🏠": House,
  "🏖": TreePalm,
  "🏆": Trophy,
  "🎵": Music,
  "🎯": Target,
  "🎮": Gamepad2,
  "🎬": Clapperboard,
  "🎁": Gift,
  "🍊": Film,
  "🌟": Sparkles,
  "🌌": Stars,
  "⭐": Star,
  "❌": CircleX,
  "✨": Sparkles,
  "✏": PenLine,
  "✅": CircleCheck,
  "⛔": PowerOff,
  "⚙": Settings,
  "☀": Sun,
};

const EMOJI_RE =
  /([\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}\u{2B00}-\u{2BFF}\u{2B50}\u{2705}\u{274C}\u{26A0}\u{26D4}]\u{FE0F}?)/gu;
const SKIP_TAGS = new Set(["SCRIPT", "STYLE", "TEXTAREA", "INPUT", "SELECT", "OPTION", "CODE", "PRE"]);

const urlCache = new Map<string, string | null>();

function maskUrl(raw: string): string | null {
  const key = raw.replace(/\uFE0F/g, "");
  if (urlCache.has(key)) return urlCache.get(key)!;
  const node = MAP[key];
  if (!Array.isArray(node)) {
    urlCache.set(key, null);
    return null;
  }
  const inner = (node as [string, Record<string, string>][])
    .map(([tag, attrs]) => {
      const a = Object.entries(attrs)
        .map(([k, v]) => `${k}="${String(v).replace(/"/g, "'")}"`)
        .join(" ");
      return `<${tag} ${a}/>`;
    })
    .join("");
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" ` +
    `stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">${inner}</svg>`;
  const url = `url("data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}")`;
  urlCache.set(key, url);
  return url;
}

function wrapTextNode(node: Text) {
  const parent = node.parentElement;
  if (!parent || SKIP_TAGS.has(parent.tagName)) return;
  if (parent.closest(".emi")) return;
  const text = node.nodeValue || "";
  if (!text) return;
  EMOJI_RE.lastIndex = 0;
  if (!EMOJI_RE.test(text)) return;
  EMOJI_RE.lastIndex = 0;
  const frag = document.createDocumentFragment();
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = EMOJI_RE.exec(text))) {
    if (m.index > last) frag.appendChild(document.createTextNode(text.slice(last, m.index)));
    const url = maskUrl(m[1]);
    if (url) {
      const span = document.createElement("span");
      span.className = "emi";
      span.setAttribute("aria-hidden", "true");
      span.style.setProperty("--emi", url);
      const glyph = document.createElement("span");
      glyph.className = "emi-g";
      glyph.textContent = m[1];
      span.appendChild(glyph);
      frag.appendChild(span);
    } else {
      frag.appendChild(document.createTextNode(m[1]));
    }
    last = m.index + m[1].length;
  }
  if (last < text.length) frag.appendChild(document.createTextNode(text.slice(last)));
  node.parentNode?.replaceChild(frag, node);
}

let observer: MutationObserver | null = null;
let timer: number | null = null;

function sweep() {
  if (!document.body) return;
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  let n = walker.nextNode();
  while (n) {
    nodes.push(n as Text);
    n = walker.nextNode();
  }
  for (const node of nodes) wrapTextNode(node);
}

/** active=true 时启动（minimal 主题）：先扫一遍，再监听后续 React 渲染。 */
export function setEmojiIcons(active: boolean) {
  if (observer) {
    observer.disconnect();
    observer = null;
  }
  if (timer) {
    window.clearTimeout(timer);
    timer = null;
  }
  if (!active) return;
  sweep();
  observer = new MutationObserver(() => {
    if (timer) return;
    timer = window.setTimeout(() => {
      timer = null;
      sweep();
    }, 80);
  });
  observer.observe(document.body, { childList: true, subtree: true, characterData: true });
}
