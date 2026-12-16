import type { Metadata } from "next";
import { Geist_Mono, Inter } from "next/font/google";
import "./globals.css";

// The app bundles the same two faces (assets/fonts). next/font serves them
// from this site, so the page makes no request to Google.
const inter = Inter({ variable: "--font-inter", subsets: ["latin"], weight: ["400", "500"] });
const geistMono = Geist_Mono({ variable: "--font-geist-mono", subsets: ["latin"], weight: "400" });

export const metadata: Metadata = {
  title: "Nudge: a small task list for your Mac",
  description: "A small, fast task list for macOS. End a task with a time and Nudge reminds you. Your coding agents can add to it through a local MCP server.",
};

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html lang="en" className={`${inter.variable} ${geistMono.variable}`}>
      <body>{children}</body>
    </html>
  );
}
