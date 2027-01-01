import logoSrc from "../assets/brosync-logo.png";

interface BroSyncLogoProps {
  className?: string;
}

export function BroSyncLogo({ className = "h-7 w-7" }: BroSyncLogoProps) {
  return (
    <img
      src={logoSrc}
      alt="BroSync"
      draggable={false}
      className={`select-none object-contain ${className}`}
    />
  );
}
