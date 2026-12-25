<template>
  <div class="page">
    <div class="page-toolbar">
      <div class="monitor-actions">
        <el-switch
          v-model="enabled"
          size="small"
          active-text="账号监控"
          :loading="savingEnabled"
          :disabled="savingRange || savingOptions || loading"
          :before-change="changeEnabled"
        />
        <span class="range-label">监控时段</span>
        <el-select
          v-model="monitoringWeekdays"
          class="weekday-select"
          multiple
          collapse-tags
          collapse-tags-tooltip
          :max-collapse-tags="1"
          :disabled="savingRange || savingEnabled || savingOptions || loading"
          placeholder="选择星期"
          @change="changeRange"
        >
          <el-option
            v-for="day in weekdayOptions"
            :key="day.value"
            :label="day.label"
            :value="day.value"
          />
        </el-select>
        <el-time-picker
          v-model="timeRange"
          is-range
          format="HH:mm"
          range-separator="至"
          start-placeholder="开始时间"
          end-placeholder="结束时间"
          :disabled="savingRange || savingEnabled || savingOptions || loading"
          @change="changeRange"
        />
        <div class="option-group">
          <span class="range-label">检测间隔</span>
          <el-select
            v-model="intervalMinutes"
            class="interval-select"
            :disabled="savingConfig || loading"
            @change="changeOptions"
          >
            <el-option
              v-for="minutes in 9"
              :key="minutes"
              :label="`${minutes + 1} 分钟`"
              :value="minutes + 1"
            />
          </el-select>
        </div>
        <div class="option-group">
          <span class="range-label">最近记录数</span>
          <el-input-number
            v-model="recentCount"
            controls-position="right"
            :min="10"
            :max="40"
            :precision="0"
            :step="1"
            :disabled="savingConfig || loading"
            @change="changeOptions"
          />
        </div>
        <el-switch
          v-model="showCheckDuration"
          size="small"
          active-text="显示耗时"
          @change="persistShowCheckDuration"
        />
        <el-button :loading="loading" :disabled="savingConfig" @click="load">刷新</el-button>
        <el-button :disabled="!hasCustomWidths" @click="resetColumnWidths">恢复默认列宽</el-button>
      </div>
    </div>

    <div v-if="savingOptions || (enabled && !inWindow)" class="monitor-status">
      <span v-if="enabled && !inWindow" class="window-hint">当前不在监控计划内</span>
      <span v-if="savingOptions" class="range-label">正在保存...</span>
    </div>

    <el-table
      :key="tableKey"
      :data="items"
      v-loading="loading"
      border
      class="compact-table"
      scrollbar-always-on
      @header-dragend="handleColumnResize"
    >
      <el-table-column
        column-key="accountName"
        prop="account_name"
        label="账号"
        :width="columnWidth('accountName')"
        min-width="98"
        fixed="left"
      />
      <el-table-column
        column-key="accountType"
        prop="account_type"
        label="类型"
        :width="columnWidth('accountType', 80)"
      />
      <el-table-column
        column-key="multiplier"
        prop="multiplier"
        label="倍率"
        :width="columnWidth('multiplier', 48)"
      >
        <template #default="{ row }">{{ Number(row.multiplier).toFixed(2) }}</template>
      </el-table-column>
      <el-table-column
        column-key="priority"
        prop="priority"
        label="优先级"
        :width="columnWidth('priority', 60)"
      />
      <el-table-column
        column-key="superPriority"
        label="超级优先"
        :width="columnWidth('superPriority', 74)"
      >
        <template #default="{ row }">
          <AccountSuperPrioritySwitch
            :account-id="row.account_id"
            :account-name="row.account_name"
            :provider="row.provider"
            :enabled="Boolean(row.super_priority)"
            :priority="row.priority"
            :status="row.account_status"
            :refresh="refreshSuperPriority"
          />
        </template>
      </el-table-column>
      <el-table-column
        column-key="testModel"
        label="测试模型"
        :width="columnWidth('testModel')"
        min-width="160"
      >
        <template #default="{ row }">
          <div v-if="displayModel(row)" class="model-with-provider">
            <ProviderLogo :provider="providerForModel(row.account_type, displayModel(row))" />
            <span>{{ displayModel(row) }}</span>
          </div>
          <span v-else>-</span>
        </template>
      </el-table-column>
      <el-table-column
        column-key="lastCheckedAt"
        label="最近检查"
        :width="columnWidth('lastCheckedAt', 98)"
      >
        <template #default="{ row }">{{ formatTime(latest(row.records)?.checked_at) }}</template>
      </el-table-column>
      <el-table-column
        column-key="recent_200_avg_throughput"
        label="近200次平均吞吐量"
        :width="columnWidth('recent_200_avg_throughput', 144)"
      >
        <template #header>
          <el-tooltip
            content="读取账号最近200条已结束真实请求窗口内，成功请求有效吞吐量的算术平均。不足200条按实际条数统计，无有效样本显示 -；不含监控探测。"
          >
            <span>近200次平均吞吐量</span>
          </el-tooltip>
        </template>
        <template #default="{ row }">
          {{ formatThroughputValue(row.recent_200_avg_throughput) }}
        </template>
      </el-table-column>
      <el-table-column
        column-key="averageDuration"
        label="平均耗时"
        :width="columnWidth('averageDuration', 76)"
      >
        <template #header>
          <el-tooltip
            content="账号最近200条已结束真实请求窗口内，成功流式请求的有效首字耗时算术平均；不含监控探测，非流式不使用总耗时代替，无有效样本显示 -。仅修改展示，不改变调度。"
          >
            <span>平均耗时</span>
          </el-tooltip>
        </template>
        <template #default="{ row }">
          <span
            :class="(row.recent_200_avg_first_token_ms ?? 0) > SLOW_THRESHOLD ? 'warning-text' : ''"
          >
            {{ avgText(row.recent_200_avg_first_token_ms) }}
          </span>
        </template>
      </el-table-column>
      <el-table-column column-key="result" label="结果" :width="columnWidth('result', 48)">
        <template #default="{ row }">
          <span
            v-if="latest(row.records)"
            :class="latest(row.records)?.success ? 'success-text' : 'failure-text'"
          >
            {{ latest(row.records)?.success ? '成功' : '失败' }}
          </span>
          <span v-else>-</span>
        </template>
      </el-table-column>
      <el-table-column
        column-key="recentChecks"
        :label="`最近${displayCount}次检测记录`"
        :width="columnWidth('recentChecks')"
        :min-width="displayCount * 16 + 16"
      >
        <template #default="{ row }">
          <div class="checks">
            <span
              v-for="(record, index) in normalized(row.records)"
              :key="index"
              class="check"
              :class="cellClass(record)"
              :title="cellTitle(record)"
              >{{ showCheckDuration ? cellDuration(record) : '' }}</span
            >
          </div>
        </template>
      </el-table-column>
    </el-table>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue';
import { monitorApi, type MonitorItem, type MonitorRecord } from '../../api/monitor';
import { settingsApi } from '../../api/settings';
import { useModelsStore } from '../../stores/models';
import ProviderLogo from '../../components/models/ProviderLogo.vue';
import AccountSuperPrioritySwitch from '../../components/accounts/AccountSuperPrioritySwitch.vue';
import { ElMessage } from 'element-plus';
import { useTableColumnWidths } from '../../composables/useTableColumnWidths';
import { formatThroughputValue } from '../../utils/token';

const { tableKey, hasCustomWidths, columnWidth, handleColumnResize, resetColumnWidths } =
  useTableColumnWidths('monitor');
const intervalMinutes = ref(2);
const recentCount = ref<number | undefined>(30);
const displayCount = ref(30);
const showCheckDuration = ref(false);
const CHECK_DURATION_DISPLAY_KEY = 'aimux.monitor.show-check-duration';
const savingOptions = ref(false);
const savingConfig = computed(
  () => savingEnabled.value || savingRange.value || savingOptions.value,
);
const SLOW_THRESHOLD = 20_000;
const models = useModelsStore();
const items = ref<MonitorItem[]>([]);
const loading = ref(false);
const enabled = ref(false);
const savingEnabled = ref(false);
const timeRange = ref<[Date, Date] | null>(null);
const monitoringWeekdays = ref<number[]>([1, 2, 3, 4, 5, 6, 7]);
const weekdayOptions = [
  { label: '周一', value: 1 },
  { label: '周二', value: 2 },
  { label: '周三', value: 3 },
  { label: '周四', value: 4 },
  { label: '周五', value: 5 },
  { label: '周六', value: 6 },
  { label: '周日', value: 7 },
];
const savingRange = ref(false);
const modelProviders = computed(
  () =>
    new Map<string, string>(
      models.items.map((model) => [`${model.type}\u0000${model.name}`, model.provider] as const),
    ),
);
let timer: number | undefined;
let clockTimer: number | undefined;
const nowTick = ref(Date.now());

let pendingLoad: Promise<void> | undefined;
const load = (): Promise<void> => {
  if (pendingLoad) return pendingLoad;
  if (savingConfig.value) return Promise.resolve();
  loading.value = true;
  pendingLoad = (async () => {
    try {
      const [result] = await Promise.all([monitorApi.list(), models.load()]);
      items.value = result.items;
      enabled.value = result.monitoring_enabled;
      timeRange.value = toRange(result.monitoring_start_time, result.monitoring_end_time);
      monitoringWeekdays.value = result.monitoring_weekdays?.length
        ? [...result.monitoring_weekdays]
        : [1, 2, 3, 4, 5, 6, 7];
      intervalMinutes.value = result.monitoring_interval_minutes;
      recentCount.value = result.monitoring_recent_count;
      displayCount.value = result.monitoring_recent_count;
    } finally {
      loading.value = false;
      pendingLoad = undefined;
    }
  })();
  return pendingLoad;
};

const refreshSuperPriority = async () => {
  // A request started before the toggle may still return the old account flags.
  await pendingLoad?.catch(() => undefined);
  await load();
};

const persistShowCheckDuration = (value: string | number | boolean) => {
  window.localStorage.setItem(CHECK_DURATION_DISPLAY_KEY, String(Boolean(value)));
};

const toTime = (value?: string | null) => {
  if (!value) return null;
  const [hours, minutes] = value.split(':').map(Number);
  if (Number.isNaN(hours) || Number.isNaN(minutes)) return null;
  const date = new Date();
  date.setHours(hours, minutes, 0, 0);
  return date;
};

const toRange = (start?: string | null, end?: string | null): [Date, Date] | null => {
  const startDate = toTime(start);
  const endDate = toTime(end);
  return startDate && endDate ? [startDate, endDate] : null;
};

const formatHHmm = (value: Date) =>
  `${String(value.getHours()).padStart(2, '0')}:${String(value.getMinutes()).padStart(2, '0')}`;

const currentWindow = () => {
  if (!timeRange.value) {
    return { monitoring_start_time: null, monitoring_end_time: null };
  }
  return {
    monitoring_start_time: formatHHmm(timeRange.value[0]),
    monitoring_end_time: formatHHmm(timeRange.value[1]),
  };
};

const currentMonitoringConfig = () => ({
  ...currentWindow(),
  monitoring_weekdays: [...monitoringWeekdays.value].sort((a, b) => a - b),
});

const inWindow = computed(() => {
  void nowTick.value;
  const now = new Date();
  const weekday = now.getDay() || 7;
  const minutes = now.getHours() * 60 + now.getMinutes();
  if (!timeRange.value) return monitoringWeekdays.value.includes(weekday);
  const toMinutes = (value: Date) => value.getHours() * 60 + value.getMinutes();
  const start = toMinutes(timeRange.value[0]);
  const end = toMinutes(timeRange.value[1]);
  if (start < end) {
    return monitoringWeekdays.value.includes(weekday) && minutes >= start && minutes <= end;
  }
  if (minutes >= start) return monitoringWeekdays.value.includes(weekday);
  if (minutes <= end) return monitoringWeekdays.value.includes(weekday === 1 ? 7 : weekday - 1);
  return false;
});

const changeEnabled = async () => {
  const next = !enabled.value;
  savingEnabled.value = true;
  try {
    await settingsApi.updateMonitoring({
      monitoring_enabled: next,
      ...currentMonitoringConfig(),
      monitoring_interval_minutes: intervalMinutes.value,
      monitoring_recent_count: displayCount.value,
    });
    ElMessage.success(next ? '账号监控已开启' : '账号监控已关闭');
    return true;
  } catch (error) {
    ElMessage.error(`更新账号监控失败：${String(error)}`);
    return false;
  } finally {
    savingEnabled.value = false;
  }
};

const changeRange = async () => {
  savingRange.value = true;
  try {
    await settingsApi.updateMonitoring({
      monitoring_enabled: enabled.value,
      ...currentMonitoringConfig(),
      monitoring_interval_minutes: intervalMinutes.value,
      monitoring_recent_count: displayCount.value,
    });
    ElMessage.success('监控时间范围已保存');
  } catch (error) {
    ElMessage.error(`更新监控时间范围失败：${String(error)}`);
  } finally {
    savingRange.value = false;
    await load();
  }
};

const changeOptions = async () => {
  if (savingConfig.value) return;
  if (
    recentCount.value == null ||
    !Number.isInteger(recentCount.value) ||
    recentCount.value < 10 ||
    recentCount.value > 40
  ) {
    ElMessage.error('最近记录数必须为 10 到 40 的整数');
    await load();
    return;
  }
  savingOptions.value = true;
  try {
    await settingsApi.updateMonitoring({
      monitoring_enabled: enabled.value,
      ...currentMonitoringConfig(),
      monitoring_interval_minutes: intervalMinutes.value,
      monitoring_recent_count: recentCount.value,
    });
    ElMessage.success('监控配置已保存，无需重启');
  } catch (error) {
    ElMessage.error(`保存监控配置失败：${String(error)}`);
  } finally {
    savingOptions.value = false;
    await load();
  }
};

const latest = (records: MonitorRecord[]) => records.at(-1);

const displayModel = (item: MonitorItem) => item.model || latest(item.records)?.model || '';

const providerForModel = (type: string, name?: string) =>
  name ? modelProviders.value.get(`${type}\u0000${name}`) : undefined;

const normalized = (records: MonitorRecord[]) => {
  const recent = records.slice(-displayCount.value);
  const emptyCount = displayCount.value - recent.length;
  return Array.from(
    { length: displayCount.value },
    (_, index) => recent[index - emptyCount] ?? null,
  );
};

const avgText = (duration?: number) =>
  duration == null ? '-' : `${(duration / 1000).toFixed(2)} 秒`;

const formatTime = (value?: string) => {
  if (!value) return '-';
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString('zh-CN', { hour12: false });
};

const cellClass = (record: MonitorRecord | null) => {
  if (!record) return 'empty';
  if (!record.success) return 'fail';
  return (record.duration_ms ?? 0) > SLOW_THRESHOLD ? 'slow' : 'ok';
};

const cellDuration = (record: MonitorRecord | null) => {
  if (!record) return '';
  if (record.duration_ms == null) return '—';
  const seconds = record.duration_ms / 1000;
  const rounded = Math.round(seconds);
  return rounded >= 100 ? '99+' : String(rounded);
};

const cellTitle = (record: MonitorRecord | null) => {
  if (!record) return '暂无监控记录';
  const result = record.success ? '成功' : '失败';
  const duration =
    record.duration_ms == null ? '-' : `${(record.duration_ms / 1000).toFixed(2)} 秒`;
  const error = record.success ? '' : `，错误：${record.error_message || record.error_code || '-'}`;
  return `${formatTime(record.checked_at)}，${result}，探测耗时：${duration}，状态码：${record.status_code ?? '-'}${error}`;
};

onMounted(() => {
  showCheckDuration.value = window.localStorage.getItem(CHECK_DURATION_DISPLAY_KEY) === 'true';
  load();
  timer = window.setInterval(load, 30_000);
  clockTimer = window.setInterval(() => {
    nowTick.value = Date.now();
  }, 30_000);
});
onUnmounted(() => {
  if (timer !== undefined) window.clearInterval(timer);
  if (clockTimer !== undefined) window.clearInterval(clockTimer);
});
</script>

<style scoped>
.page-toolbar {
  white-space: nowrap;
}
.monitor-actions,
.option-group,
.monitor-status {
  display: flex;
  align-items: center;
  gap: 6px;
}
.monitor-actions {
  flex-wrap: wrap;
}
.monitor-status {
  justify-content: flex-end;
  margin: -10px 0 8px;
}
.weekday-select {
  width: 144px;
}
.monitor-actions :deep(.el-select__wrapper) {
  padding-inline: 6px;
  gap: 4px;
}

.monitor-actions :deep(.el-date-editor.el-range-editor) {
  flex: 0 0 176px;
  width: 176px;
}

.interval-select {
  width: 88px;
}
.option-group .el-input-number {
  width: 80px;
}
.monitor-actions .el-button {
  margin-left: 0;
  padding-inline: 10px;
}

.range-label {
  color: #606266;
  font-size: 13px;
}

.window-hint {
  color: #e0a800;
  font-size: 12px;
}

.model-with-provider {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.checks {
  display: flex;
  gap: 0;
  height: 26px;
  align-items: center;
}

.check {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 1 1 16px;
  max-width: 20px;
  height: 20px;
  border-right: 1px solid white;
  color: #fff;
  font-family: Arial, sans-serif;
  font-size: 9px;
  font-variant-numeric: tabular-nums;
  line-height: 1;
  white-space: nowrap;
}

.empty {
  background: #9ca3af;
}

.ok {
  background: #2e9f63;
}

.fail {
  background: #c43d4b;
}

.slow {
  background: #e0a800;
  color: #303133;
}

.check:first-child {
  border-radius: 3px 0 0 3px;
}

.check:last-child {
  border-radius: 0 3px 3px 0;
}

.success-text {
  color: #2e9f63;
}

.failure-text {
  color: #c43d4b;
  font-weight: 600;
}
</style>
