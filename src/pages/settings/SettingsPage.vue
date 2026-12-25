<template>
  <div class="page">
    <div class="page-toolbar page-toolbar-end">
      <el-button type="primary" :loading="saving" @click="save">保存设置</el-button>
    </div>
    <el-card class="settings-card">
      <el-form :model="form" label-width="120px" class="settings-form">
        <div class="settings-grid">
          <el-form-item v-if="auth.desktop" label="监听地址">
            <el-input v-model="form.host" />
          </el-form-item>
          <el-form-item v-if="auth.desktop" label="端口">
            <el-input-number v-model="form.port" :min="1" :max="65535" />
          </el-form-item>
          <el-form-item label="重试次数">
            <el-input-number v-model="form.request_retry_attempts" :min="1" :max="20" />
          </el-form-item>
          <el-form-item v-if="auth.desktop" label="开机自启">
            <el-switch v-model="form.launch_at_login" />
          </el-form-item>
          <el-form-item v-if="auth.desktop" label="启用上游代理">
            <el-switch v-model="form.upstream_proxy_enabled" />
          </el-form-item>
          <el-form-item v-if="auth.desktop" label="上游代理地址">
            <el-input v-model="form.upstream_proxy_url" />
          </el-form-item>

          <el-divider content-position="left">API 请求地址</el-divider>
          <el-form-item label="OpenAI 请求地址" label-width="150px">
            <div class="address-field">
              <el-input :model-value="openaiAddress" readonly>
                <template #append>
                  <el-button
                    title="复制 OpenAI 请求地址"
                    @click="copyAddress('OpenAI', openaiAddress)"
                  >
                    <el-icon><CopyDocument /></el-icon>复制
                  </el-button>
                </template>
              </el-input>
            </div>
          </el-form-item>
          <el-form-item label="Anthropic 请求地址" label-width="150px">
            <div class="address-field">
              <el-input :model-value="anthropicAddress" readonly>
                <template #append>
                  <el-button
                    title="复制 Anthropic 请求地址"
                    @click="copyAddress('Anthropic', anthropicAddress)"
                  >
                    <el-icon><CopyDocument /></el-icon>复制
                  </el-button>
                </template>
              </el-input>
            </div>
          </el-form-item>
          <el-form-item label="API Token">
            <el-input
              :model-value="
                auth.user?.api_token_prefix ? `${auth.user.api_token_prefix}…` : '未设置'
              "
              readonly
            >
              <template #append><el-button @click="resetToken">重置</el-button></template>
            </el-input>
          </el-form-item>
          <el-form-item v-if="!auth.desktop" label="登录密码"
            ><el-button @click="openPassword">修改密码</el-button></el-form-item
          >
          <el-form-item v-if="auth.desktop" label="数据目录">
            <el-button @click="openDataDirectory">打开数据目录</el-button>
          </el-form-item>
        </div>
      </el-form>
    </el-card>
    <TokenDialog v-model="tokenVisible" :token="newToken" @closed="newToken = ''" />
    <el-dialog
      v-model="passwordVisible"
      title="修改登录密码"
      width="440px"
      :close-on-click-modal="false"
    >
      <el-form label-width="90px" @submit.prevent="changePassword">
        <el-alert v-if="passwordError" :title="passwordError" type="error" :closable="false" />
        <el-form-item label="当前密码"
          ><el-input
            v-model="currentPassword"
            type="password"
            show-password
            autocomplete="current-password"
        /></el-form-item>
        <el-form-item label="新密码"
          ><el-input
            v-model="nextPassword"
            type="password"
            show-password
            autocomplete="new-password"
        /></el-form-item>
        <el-form-item label="确认密码"
          ><el-input
            v-model="confirmPassword"
            type="password"
            show-password
            autocomplete="new-password"
        /></el-form-item>
      </el-form>
      <template #footer
        ><el-button @click="passwordVisible = false">取消</el-button
        ><el-button type="primary" :loading="passwordSaving" @click="changePassword"
          >保存并重新登录</el-button
        ></template
      >
    </el-dialog>
    <el-card class="priority-card">
      <template #header>优先级扣减策略</template>
      <el-form
        ref="priorityFormRef"
        :model="form"
        :rules="priorityRules"
        label-width="155px"
        class="settings-form"
      >
        <div class="priority-row">
          <el-form-item label="首字超时（秒）">
            <el-input-number v-model="form.first_token_timeout_seconds" :min="1" />
          </el-form-item>
          <el-form-item label="优先级扣减数" prop="first_token_timeout_priority_penalty">
            <el-input-number
              v-model="form.first_token_timeout_priority_penalty"
              :min="1"
              :max="8"
              :step="1"
              step-strictly
              :precision="0"
            />
          </el-form-item>
        </div>
        <div class="priority-row">
          <el-form-item label="上游超时（秒）">
            <el-input-number v-model="form.upstream_timeout_seconds" :min="1" />
          </el-form-item>
          <el-form-item label="优先级扣减数" prop="upstream_timeout_priority_penalty">
            <el-input-number
              v-model="form.upstream_timeout_priority_penalty"
              :min="1"
              :max="8"
              :step="1"
              step-strictly
              :precision="0"
            />
          </el-form-item>
        </div>
        <el-form-item label="请求失败扣减数" prop="request_failure_priority_penalty">
          <el-input-number
            v-model="form.request_failure_priority_penalty"
            :min="1"
            :max="8"
            :step="1"
            step-strictly
            :precision="0"
          />
        </el-form-item>
        <p class="priority-help">
          首字超时、上游超时分别按对应策略扣减，其他失败使用请求失败扣减数。每次失败只扣一次，优先级最低为
          0。保存后对后续请求生效。
        </p>
        <p class="priority-help">
          以下三项策略仅统计总输入（缓存 + 非缓存）大于 6000 Token
          的真实网关流式请求。其他请求不累计、不清零，策略开启时也不加分。
          按账号独立计数，连续达到设定次数后扣分并清零。任一指标表现不佳时不加分，多项同时触发时合并扣分，最低为
          0。 有效请求失败或重启会清空计数，修改策略仅重置该项计数。
        </p>
        <el-divider content-position="left">连续低缓存率扣减</el-divider>
        <el-form-item label="启用缓存率策略">
          <el-switch v-model="form.low_cache_priority_enabled" />
        </el-form-item>
        <div class="priority-row">
          <el-form-item label="连续低缓存次数" prop="low_cache_consecutive">
            <el-input-number
              v-model="form.low_cache_consecutive"
              :min="1"
              :max="1000"
              :precision="0"
              step-strictly
              :disabled="!form.low_cache_priority_enabled"
            />
          </el-form-item>
          <el-form-item label="缓存率低于（%）" prop="low_cache_threshold_percent">
            <el-input-number
              v-model="form.low_cache_threshold_percent"
              :min="1"
              :max="100"
              :precision="0"
              step-strictly
              :disabled="!form.low_cache_priority_enabled"
            />
          </el-form-item>
          <el-form-item label="优先级扣减数" prop="low_cache_priority_penalty">
            <el-input-number
              v-model="form.low_cache_priority_penalty"
              :min="1"
              :max="8"
              :precision="0"
              step-strictly
              :disabled="!form.low_cache_priority_enabled"
            />
          </el-form-item>
        </div>
        <p class="priority-help">缓存率严格低于阈值时累计，达到阈值或缺少有效缓存数据时清零。</p>
        <el-divider content-position="left">连续首字慢扣减</el-divider>
        <el-form-item label="启用首字慢策略">
          <el-switch v-model="form.slow_first_token_enabled" />
        </el-form-item>
        <div class="priority-row">
          <el-form-item label="连续首字慢次数" prop="slow_first_token_consecutive">
            <el-input-number
              v-model="form.slow_first_token_consecutive"
              :min="1"
              :max="1000"
              :precision="0"
              step-strictly
              :disabled="!form.slow_first_token_enabled"
            />
          </el-form-item>
          <el-form-item label="首字高于（秒）" prop="slow_first_token_threshold_seconds">
            <el-input-number
              v-model="form.slow_first_token_threshold_seconds"
              :min="1"
              :max="86400"
              :precision="0"
              step-strictly
              :disabled="!form.slow_first_token_enabled"
            />
          </el-form-item>
          <el-form-item label="优先级扣减数" prop="slow_first_token_priority_penalty">
            <el-input-number
              v-model="form.slow_first_token_priority_penalty"
              :min="1"
              :max="8"
              :precision="0"
              step-strictly
              :disabled="!form.slow_first_token_enabled"
            />
          </el-form-item>
        </div>
        <p class="priority-help">
          首字耗时严格高于阈值时累计，达标或缺少首字数据时清零。不影响首字超时和重试。
        </p>
        <el-divider content-position="left">连续吞吐量低扣减</el-divider>
        <el-form-item label="启用吞吐量策略">
          <el-switch v-model="form.throughput_average_enabled" />
        </el-form-item>
        <div class="priority-row">
          <el-form-item label="连续低吞吐次数" prop="throughput_average_window">
            <el-input-number
              v-model="form.throughput_average_window"
              :min="1"
              :max="1000"
              :precision="0"
              step-strictly
              :disabled="!form.throughput_average_enabled"
            />
          </el-form-item>
          <el-form-item label="吞吐量低于（Token/秒）" prop="throughput_average_threshold">
            <el-input-number
              v-model="form.throughput_average_threshold"
              :min="0.01"
              :max="100000"
              :precision="2"
              :step="1"
              :disabled="!form.throughput_average_enabled"
            />
          </el-form-item>
          <el-form-item label="优先级扣减数" prop="throughput_average_priority_penalty">
            <el-input-number
              v-model="form.throughput_average_priority_penalty"
              :min="1"
              :max="8"
              :precision="0"
              step-strictly
              :disabled="!form.throughput_average_enabled"
            />
          </el-form-item>
        </div>
        <p class="priority-help">
          单次吞吐量严格低于阈值时累计，达标或缺少有效吞吐量时清零。持续低于阈值时，每满设定次数扣减一次。
        </p>
      </el-form>
    </el-card>
  </div>
</template>
<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import { ElMessage, ElMessageBox } from 'element-plus';
import type { FormInstance, FormRules } from 'element-plus';
import { CopyDocument } from '@element-plus/icons-vue';
import { settingsApi, type Settings } from '../../api/settings';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { disable, enable, isEnabled } from '@tauri-apps/plugin-autostart';
import { authApi } from '../../api/auth';
import { useAuthStore } from '../../stores/auth';
import TokenDialog from '../../components/auth/TokenDialog.vue';
const auth = useAuthStore();
const tokenVisible = ref(false);
const newToken = ref('');
const resetToken = async () => {
  try {
    await ElMessageBox.confirm(
      '重置后旧 API Token 立即失效，请更新所有调用客户端。',
      '重置 API Token',
      { type: 'warning' },
    );
  } catch {
    return;
  }
  try {
    const result = await authApi.resetToken();
    newToken.value = result.token;
    tokenVisible.value = true;
    await auth.refresh();
  } catch (e) {
    ElMessage.error(String(e));
  }
};
const passwordVisible = ref(false);
const currentPassword = ref('');
const nextPassword = ref('');
const confirmPassword = ref('');
const passwordError = ref('');
const passwordSaving = ref(false);
const openPassword = () => {
  currentPassword.value = '';
  nextPassword.value = '';
  confirmPassword.value = '';
  passwordError.value = '';
  passwordVisible.value = true;
};
const changePassword = async () => {
  passwordError.value = '';
  if (!currentPassword.value || nextPassword.value.length < 8) {
    passwordError.value = '请输入当前密码及至少 8 位新密码';
    return;
  }
  if (nextPassword.value !== confirmPassword.value) {
    passwordError.value = '两次新密码不一致';
    return;
  }
  passwordSaving.value = true;
  try {
    await authApi.changePassword(currentPassword.value, nextPassword.value);
    passwordVisible.value = false;
    currentPassword.value = '';
    nextPassword.value = '';
    confirmPassword.value = '';
    window.dispatchEvent(new CustomEvent('aimux-auth-required'));
  } catch (e) {
    passwordError.value = String(e);
  } finally {
    passwordSaving.value = false;
  }
};
const form = reactive<Settings>({
  host: '127.0.0.1',
  port: 7789,
  upstream_timeout_seconds: 300,
  first_token_timeout_seconds: 60,
  request_retry_attempts: 10,
  first_token_timeout_priority_penalty: 1,
  upstream_timeout_priority_penalty: 1,
  request_failure_priority_penalty: 2,
  low_cache_priority_enabled: false,
  low_cache_consecutive: 5,
  low_cache_threshold_percent: 85,
  low_cache_priority_penalty: 3,
  slow_first_token_enabled: false,
  slow_first_token_consecutive: 5,
  slow_first_token_threshold_seconds: 10,
  slow_first_token_priority_penalty: 2,
  throughput_average_enabled: false,
  throughput_average_window: 20,
  throughput_average_threshold: 10,
  throughput_average_priority_penalty: 2,
  upstream_proxy_enabled: false,
  upstream_proxy_url: 'http://127.0.0.1:7890',
  monitoring_enabled: true,
  monitoring_interval_minutes: 2,
  monitoring_recent_count: 30,
  monitoring_start_time: null,
  monitoring_end_time: null,
  monitoring_weekdays: [1, 2, 3, 4, 5, 6, 7],
  local_token: '',
  launch_at_login: false,
});
const saving = ref(false);
const priorityFormRef = ref<FormInstance>();
const penaltyRule = {
  type: 'integer' as const,
  required: true,
  min: 1,
  max: 8,
  message: '请输入 1 到 8 的整数',
  trigger: 'change',
};
const priorityRules: FormRules<Settings> = {
  first_token_timeout_priority_penalty: [penaltyRule],
  upstream_timeout_priority_penalty: [penaltyRule],
  request_failure_priority_penalty: [penaltyRule],
  low_cache_priority_penalty: [penaltyRule],
  slow_first_token_priority_penalty: [penaltyRule],
  throughput_average_priority_penalty: [penaltyRule],
  throughput_average_window: [{ ...penaltyRule, max: 1000, message: '请输入 1 到 1000 的整数' }],
  throughput_average_threshold: [
    {
      type: 'number',
      required: true,
      min: 0.01,
      max: 100000,
      message: '请输入 0.01 到 100000 的吞吐量阈值',
      trigger: 'change',
    },
  ],
  slow_first_token_consecutive: [{ ...penaltyRule, max: 1000, message: '请输入 1 到 1000 的整数' }],
  slow_first_token_threshold_seconds: [
    { ...penaltyRule, max: 86400, message: '请输入 1 到 86400 的整数' },
  ],
  low_cache_consecutive: [{ ...penaltyRule, max: 1000, message: '请输入 1 到 1000 的整数' }],
  low_cache_threshold_percent: [{ ...penaltyRule, max: 100, message: '请输入 1 到 100 的整数' }],
};
const gatewayHost = computed(() => {
  const host = form.host.trim();
  return !host || host === '0.0.0.0' ? '127.0.0.1' : host;
});
const gatewayOrigin = computed(() =>
  auth.desktop ? `http://${gatewayHost.value}:${form.port}` : window.location.origin,
);
const openaiAddress = computed(() => `${gatewayOrigin.value}/v1`);
const anthropicAddress = computed(() => gatewayOrigin.value);

onMounted(async () => {
  Object.assign(form, await settingsApi.get());
  if (isTauri()) {
    try {
      form.launch_at_login = await isEnabled();
    } catch (error) {
      ElMessage.warning(`读取开机自启状态失败：${String(error)}`);
    }
  }
});
const syncAutostart = async (desired: boolean) => {
  if (!isTauri()) return;
  const current = await isEnabled();
  if (current === desired) return;
  if (desired) await enable();
  else await disable();
};

const save = async () => {
  if (!(await priorityFormRef.value?.validate().catch(() => false))) return;
  saving.value = true;
  try {
    await syncAutostart(form.launch_at_login);
    await settingsApi.update(form);
    ElMessage.success('设置已保存');
  } catch (error) {
    ElMessage.error(`保存设置失败：${String(error)}`);
  } finally {
    saving.value = false;
  }
};
const openDataDirectory = () =>
  invoke('open_data_directory').catch((e) => ElMessage.error(String(e)));

const copyAddress = async (name: string, address: string) => {
  try {
    await navigator.clipboard.writeText(address);
    ElMessage.success(`${name} 请求地址已复制`);
  } catch (error) {
    ElMessage.error(`复制失败：${String(error)}`);
  }
};
</script>

<style scoped lang="scss">
.settings-card,
.priority-card {
  --el-card-padding: 14px;
  --el-component-size: 28px;
  --el-font-size-base: 13px;
}

.settings-form {
  max-width: 1180px;

  :deep(.el-form-item) {
    margin-bottom: 10px;
  }

  :deep(.el-form-item.is-error) {
    margin-bottom: 18px;
  }

  :deep(.el-form-item__label),
  :deep(.el-form-item__content) {
    font-size: 13px;
    line-height: var(--el-component-size);
  }

  :deep(.el-form-item__label),
  :deep(.el-input-number),
  :deep(.el-switch),
  :deep(.el-button) {
    height: var(--el-component-size);
  }

  :deep(.el-button) {
    padding: 5px 12px;
  }

  :deep(.el-divider) {
    margin: 16px 0;
  }

  :deep(.el-divider__text) {
    padding-inline: 10px;
    font-size: 13px;
    font-weight: 600;
  }
}

.priority-card {
  margin-top: 10px;
}

.priority-card :deep(.el-card__header) {
  padding: 10px 14px;
  font-size: 14px;
  font-weight: 600;
}

.priority-card :deep(.el-form-item__label) {
  white-space: nowrap;
}

.priority-row {
  display: flex;
  flex-wrap: wrap;
  column-gap: 16px;
}

.priority-card :deep(.el-input-number) {
  width: 128px;
}

.priority-help {
  margin: 0 0 0 155px;
  color: var(--el-text-color-secondary);
  font-size: 12px;
  line-height: 1.5;
}

.settings-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px 20px;
}

.settings-grid :deep(.el-divider) {
  grid-column: 1 / -1;
  margin: 4px 0;
}

.settings-grid :deep(.el-form-item) {
  min-width: 0;
  margin-bottom: 0;
}

.settings-grid :deep(.el-input-number),
.settings-grid :deep(.el-input) {
  max-width: 100%;
}

.address-field {
  display: flex;
  width: 100%;
}

.address-field :deep(.el-input) {
  flex: 1;
}

@media (max-width: 1050px) {
  .settings-grid {
    grid-template-columns: 1fr;
  }

  .settings-grid :deep(.el-divider) {
    grid-column: auto;
  }
}
</style>
