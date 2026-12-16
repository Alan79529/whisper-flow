import { useEffect, useState } from "react";
import { Dashboard } from "./components/Dashboard";
import { FloatingPill } from "./components/FloatingPill";

function isPillHash(): boolean {
  return window.location.hash === "#pill";
}

export default function App() {
  const [pill, setPill] = useState(isPillHash);

  useEffect(() => {
    const onHash = () => setPill(isPillHash());
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  useEffect(() => {
    document.documentElement.classList.toggle("pill-mode", pill);
    document.body.classList.toggle("pill-mode", pill);
    if (pill) {
      document.documentElement.classList.remove("dark");
    }
    return () => {
      document.documentElement.classList.remove("pill-mode");
      document.body.classList.remove("pill-mode");
    };
  }, [pill]);

  return pill ? <FloatingPill /> : <Dashboard />;
}
