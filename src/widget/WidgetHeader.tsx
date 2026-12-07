import type { Settings } from "../types";
import type { WeekModel } from "./useWeekModel";
import { dateRangeLabel } from "../scheduleUtils";
import { ArrowLeft, ArrowRight, Check, Cloud, Pencil, Xmark } from "./icons";

interface WidgetHeaderProps {
  settings: Settings;
  model: WeekModel;
  scheduleLabel: string;
  canInteract: boolean;
  canSwitchWeek: boolean;
  editing: boolean;
  weatherOpen: boolean;
  onPrev: () => void;
  onNext: () => void;
  onToggleEdit: () => void;
  onToggleWeather: () => void;
}

export default function WidgetHeader({
  settings,
  model,
  scheduleLabel,
  canInteract,
  canSwitchWeek,
  editing,
  weatherOpen,
  onPrev,
  onNext,
  onToggleEdit,
  onToggleWeather
}: WidgetHeaderProps) {
  const singleView = model.singleDay;
  const title = singleView
    ? (model.all[model.offset]?.weekday ?? "课表")
    : model.week
      ? `第 ${model.week.week} 周`
      : scheduleLabel;
  const range = dateRangeLabel(model.days);
  const showSwitch = canInteract && !editing && (singleView || canSwitchWeek);

  return (
    <div className="schedule-header">
      <div className="header-left">
        {showSwitch ? (
          <div className="week-switch">
            <button
              className="week-nav"
              onClick={onPrev}
              disabled={!singleView && model.index <= 0}
              aria-label={singleView ? "前一天" : "上一周"}
            >
              <ArrowLeft width={12} height={12} />
            </button>
            <span className="schedule-title">{title}</span>
            <button
              className="week-nav"
              onClick={onNext}
              disabled={!singleView && model.index >= model.total - 1}
              aria-label={singleView ? "后一天" : "下一周"}
            >
              <ArrowRight width={12} height={12} />
            </button>
          </div>
        ) : (
          <span className="schedule-title">{title}</span>
        )}
      </div>

      {settings.panel.showHeader && range && <span className="header-range">{range}</span>}

      {canInteract && (
        <>
          <button
            className={`edit-toggle${editing ? " active" : ""}`}
            onClick={onToggleEdit}
            aria-label={editing ? "退出编辑" : "编辑课表"}
            title={editing ? "退出编辑" : "编辑课表"}
          >
            {editing ? <Check width={13} height={13} /> : <Pencil width={13} height={13} />}
          </button>
          {!editing && (
            <button
              className={`edit-toggle weather-toggle${weatherOpen ? " active" : ""}`}
              onClick={onToggleWeather}
              aria-label={weatherOpen ? "关闭天气" : "查看天气"}
              title={weatherOpen ? "关闭天气" : "查看天气"}
            >
              {weatherOpen ? <Xmark width={13} height={13} /> : <Cloud width={13} height={13} />}
            </button>
          )}
        </>
      )}
    </div>
  );
}
