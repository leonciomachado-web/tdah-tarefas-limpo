import { IBM_Plex_Mono, IBM_Plex_Sans } from "next/font/google";
import { CORES } from "./components/agendaUtils";
import "./globals.css";

// Deliberate type pairing (not the system font): Plex Mono for the
// numbers that make the agenda work as a schedule board (dates, times,
// workload, counts) and Plex Sans, designed to pair with Mono, for
// running text (task titles, labels). See the identity note in
// agendaUtils.ts.
const plexMono = IBM_Plex_Mono({
  subsets: ["latin"],
  weight: ["400", "500", "600", "700"],
  variable: "--font-mono",
  display: "swap",
});
const plexSans = IBM_Plex_Sans({
  subsets: ["latin"],
  weight: ["400", "500", "600", "700"],
  variable: "--font-sans",
  display: "swap",
});

export const metadata = {
  title: "Tasks — Agenda",
  manifest: "/manifest.json",
  icons: {
    icon: [
      { url: "/icon-32.png", sizes: "32x32", type: "image/png" },
      { url: "/icon-192.png", sizes: "192x192", type: "image/png" },
    ],
    apple: "/icon-192.png",
  },
};

export const viewport = {
  // Meta theme-color doesn't accept var() (it's read by the browser outside
  // of CSS, can't react to data-tema at runtime); fixed to the light theme's tone.
  themeColor: "#161a20",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={`${plexMono.variable} ${plexSans.variable}`} suppressHydrationWarning>
      <body
        style={{
          margin: 0,
          fontFamily: "var(--font-sans)",
          color: CORES.texto,
          background: CORES.fundoPagina,
        }}
      >
        {/* Applies the saved theme BEFORE the first paint. `next/script` with
            strategy="beforeInteractive" does NOT achieve this in the App
            Router: it only queues the script (__next_s.push(...)) to run
            after the main-app.js bundle loads and starts hydrating, so
            every navigation painted light and flickered to dark an instant
            later. A raw <script> tag, first child of <body>, is executed by
            the browser during HTML parsing, before the rest of body paints
            (same mechanism as next-themes). suppressHydrationWarning on
            <html> avoids the data-tema attribute mismatch warning, which is
            expected here (React never writes that attribute). */}
        <script
          suppressHydrationWarning
          dangerouslySetInnerHTML={{
            __html: `try{if(localStorage.getItem("tarefas:tema")==="escuro"){document.documentElement.setAttribute("data-tema","escuro");}}catch(e){}`,
          }}
        />
        {children}
      </body>
    </html>
  );
}
