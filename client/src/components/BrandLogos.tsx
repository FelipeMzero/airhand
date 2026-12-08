// Logos institucionais HRMJ + ISMS lado a lado no canto superior esquerdo e na página Sobre.
import hrmjLogo from "../assets/logos/hrmj.png";
import ismsLogo from "../assets/logos/isms.png";

export function BrandLogos({ compact = false }: { compact?: boolean }) {
  return (
    <div
      className={`brand-logos ${compact ? "compact" : ""}`}
      title="HRMJ — Hospital Regional de Oriximiná Menino Jesus · Instituto Mais Saúde"
      data-tauri-drag-region="false"
    >
      <img
        src={hrmjLogo}
        alt="HRMJ - Hospital Regional de Oriximiná Menino Jesus"
        className="brand-logo hrmj"
        draggable={false}
      />
      <span className="brand-sep" aria-hidden />
      <img
        src={ismsLogo}
        alt="Instituto Mais Saúde"
        className="brand-logo isms"
        draggable={false}
      />
    </div>
  );
}
