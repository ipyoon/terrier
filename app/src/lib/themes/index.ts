export type Theme = {
  name: string;
  // Optional stylesheets that load the theme's fonts
  fontsHrefs?: string[];
  vars: Record<string, string>;
};

// ScottyLabs brand, from scottylabs.org. Used for every page.
export const scottylabsTheme: Theme = {
  name: "ScottyLabs",
  fontsHrefs: [
    "https://api.fontshare.com/v2/css?f[]=satoshi@400,500,700&display=swap",
    "https://fonts.googleapis.com/css2?family=JetBrains+Mono:wght@400;500&display=swap",
  ],
  vars: {
    "--bg": "#ffffff",
    "--surface": "#ffffff",
    // Quiet fill for hovered rows and menus. Structure comes from lines, not filled boxes.
    "--card": "#f6f6f6",
    "--text": "#000000",
    "--text-muted": "#595959",
    "--border": "#e3e3e3",
    // Lines that mark a control or carry the page, dark enough to see on their own.
    "--border-strong": "#8c8c8c",
    "--action": "#000000",
    "--on-action": "#ffffff",
    "--accent": "#1f4ce0",
    "--accent-soft": "#e4e9fb",
    "--on-accent": "#ffffff",
    "--focus": "#1f4ce0",
    "--success": "#1e7a34",
    "--warning": "#b54708",
    "--error": "#d92626",
    "--on-error": "#ffffff",
    "--shadow": "0 8px 24px rgb(0 0 0 / 0.15)",
    "--backdrop": "rgb(0 0 0 / 0.4)",
    "--radius": "6px",
    "--brand-cyan": "#40d2fc",
    "--brand-blue": "#1f4ce0",
    "--brand-red": "#fb1a32",
    "--brand-gradient": "linear-gradient(90deg, #40d2fc, #1f4ce0, #fb1a32)",
    // Marks focused inputs. It skips the cyan, which is too pale to see on white.
    "--focus-gradient": "linear-gradient(90deg, #1f4ce0, #fb1a32)",
    "--font-body": "Satoshi, system-ui, sans-serif",
    "--font-heading": "Satoshi, system-ui, sans-serif",
    "--ease": "cubic-bezier(0.2, 0.7, 0.2, 1)",
    "--font-mono": '"JetBrains Mono", ui-monospace, monospace',
    "color-scheme": "light",
  },
};

export function themeStyle(theme: Theme) {
  return Object.entries(theme.vars)
    .map(([name, value]) => `${name}: ${value}`)
    .join("; ");
}
