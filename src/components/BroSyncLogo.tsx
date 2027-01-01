import { useId } from "react";

interface BroSyncLogoProps {
  className?: string;
}

export function BroSyncLogo({ className = "h-7 w-7" }: BroSyncLogoProps) {
  const uid = useId();
  const bgId = `${uid}-bg`;
  const mintId = `${uid}-mint`;
  const cobaltId = `${uid}-cobalt`;

  return (
    <svg
      viewBox="0 0 100 100"
      className={className}
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
    >
      <defs>
        <linearGradient
          id={bgId}
          x1="15"
          y1="8"
          x2="85"
          y2="95"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#222429" />
          <stop offset="55%" stopColor="#15171B" />
          <stop offset="100%" stopColor="#0D0E11" />
        </linearGradient>
        <linearGradient
          id={mintId}
          x1="85"
          y1="15"
          x2="15"
          y2="85"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#34D399" />
          <stop offset="100%" stopColor="#059669" />
        </linearGradient>
        <linearGradient
          id={cobaltId}
          x1="15"
          y1="15"
          x2="85"
          y2="85"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#60A5FA" />
          <stop offset="100%" stopColor="#2563EB" />
        </linearGradient>
      </defs>
      <rect
        x="3"
        y="3"
        width="94"
        height="94"
        rx="22"
        fill={`url(#${bgId})`}
        stroke="rgba(255,255,255,0.14)"
        strokeWidth="2"
      />
      <rect x="20" y="25" width="44" height="11" rx="5.5" fill={`url(#${mintId})`} />
      <circle cx="75" cy="30.5" r="5.5" fill="#6EE7B7" />
      <rect x="30" y="44.5" width="50" height="11" rx="5.5" fill={`url(#${cobaltId})`} />
      <circle cx="20" cy="50" r="5.5" fill="#93C5FD" />
      <rect
        x="20"
        y="64"
        width="44"
        height="11"
        rx="5.5"
        fill={`url(#${mintId})`}
        fillOpacity="0.88"
      />
      <circle cx="75" cy="69.5" r="5.5" fill="#3B82F6" />
    </svg>
  );
}
